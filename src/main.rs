#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

//! Photo Resizer — a small, fast batch image resizer for delivering photos.
//!
//! Drop a batch of photos onto the window, choose a size and a folder name,
//! and get high-quality copies written next to the originals.

mod i18n;
mod processing;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use display_info::DisplayInfo;
use i18n::{
    load_keep_metadata, load_long_edge, load_quality, save_keep_metadata, save_long_edge,
    save_quality, Language,
};
use iced::font::Weight;
use iced::futures::channel::mpsc::unbounded;
use iced::keyboard;
use iced::widget::image::Handle as ImageHandle;
use iced::widget::{
    button, checkbox, column, container, progress_bar, row, scrollable, slider, text, text_input,
    tooltip, Space,
};
use iced::{
    theme, window, Alignment, Border, Color, Element, Font, Length, Size, Subscription, Task, Theme,
};
use iced_font_awesome::fa_icon_solid;
use processing::{
    collect_images, format_bytes, parse_long_edge, process_image, unique_output_path,
    validate_folder_name, FolderNameError, ProcessError, ProcessedImage, ResizeOptions,
    JPEG_QUALITY, LONG_EDGE_PRESETS,
};

// ---------------------------------------------------------------------------
// Palette (Tailwind "stone", matching the photographer's website)
// ---------------------------------------------------------------------------

const STONE_50: Color = Color::from_rgb8(250, 250, 249);
const STONE_100: Color = Color::from_rgb8(245, 245, 244);
const STONE_200: Color = Color::from_rgb8(231, 229, 228);
const STONE_300: Color = Color::from_rgb8(214, 211, 209);
const STONE_400: Color = Color::from_rgb8(168, 162, 158);
const STONE_500: Color = Color::from_rgb8(120, 113, 108);
const STONE_800: Color = Color::from_rgb8(41, 37, 36);
const STONE_900: Color = Color::from_rgb8(28, 25, 23);
const WHITE: Color = Color::WHITE;
const EMERALD: Color = Color::from_rgb8(16, 185, 129);
const AMBER: Color = Color::from_rgb8(180, 83, 9);
const RED: Color = Color::from_rgb8(185, 28, 28);
const RED_50: Color = Color::from_rgb8(254, 242, 242);
const RED_200: Color = Color::from_rgb8(254, 202, 202);

const BOLD: Font = Font {
    weight: Weight::Bold,
    ..Font::DEFAULT
};

const SIDEBAR_WIDTH: f32 = 340.0;

const FLAG_EN: &[u8] = include_bytes!("../assets/flags/en.png");
const FLAG_SV: &[u8] = include_bytes!("../assets/flags/sv.png");

static FLAG_EN_HANDLE: LazyLock<ImageHandle> = LazyLock::new(|| flag_handle(FLAG_EN));
static FLAG_SV_HANDLE: LazyLock<ImageHandle> = LazyLock::new(|| flag_handle(FLAG_SV));

fn flag_handle(bytes: &[u8]) -> ImageHandle {
    let image = image::load_from_memory(bytes)
        .expect("bundled flag images must be valid PNGs")
        .into_rgba8();
    let (width, height) = (image.width(), image.height());
    ImageHandle::from_rgba(width, height, image.into_raw())
}

// ---------------------------------------------------------------------------
// Application state
// ---------------------------------------------------------------------------

fn main() -> iced::Result {
    // Decoding large photos is memory-hungry. Eight workers is plenty to keep
    // a fast batch moving without spiking RAM on high-core-count machines.
    let workers = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(4)
        .clamp(2, 8);
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .build_global();

    iced::application(App::boot, update, view)
        .title("Photo Resizer")
        .theme(app_theme())
        .window(window::Settings {
            size: initial_window_size(),
            min_size: Some(Size::new(880.0, 620.0)),
            position: window::Position::Centered,
            icon: window_icon(),
            ..window::Settings::default()
        })
        .subscription(subscription)
        .style(|_state, _theme| theme::Style {
            background_color: STONE_100,
            text_color: STONE_900,
        })
        .antialiasing(true)
        .run()
}

/// Opens the window at roughly 60% of the primary display and never smaller
/// than a comfortable editing size.
fn initial_window_size() -> Size {
    let fallback = Size::new(1180.0, 780.0);

    let Ok(displays) = DisplayInfo::all() else {
        return fallback;
    };

    let Some(display) = displays
        .iter()
        .find(|display| display.is_primary)
        .or_else(|| displays.first())
    else {
        return fallback;
    };

    let scale = if display.scale_factor > 0.0 {
        display.scale_factor
    } else {
        1.0
    };

    let width = display.width as f32 / scale * 0.6;
    let height = display.height as f32 / scale * 0.6;

    Size::new(width.max(960.0), height.max(680.0))
}

/// Loads the app icon that ships with the binary.
fn window_icon() -> Option<window::Icon> {
    let bytes = include_bytes!("../assets/icons/icon-256.png");
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = (image.width(), image.height());
    window::icon::from_rgba(image.into_raw(), width, height).ok()
}

struct App {
    files: Vec<PhotoFile>,
    language: Language,
    quality: u8,
    long_edge: u32,
    long_edge_input: String,
    long_edge_invalid: bool,
    keep_metadata: bool,
    output_base: Option<PathBuf>,
    folder_name: String,
    folder_error: Option<FolderNameError>,
    notice: Option<Notice>,
    drop_tally: DropTally,
    hovered: bool,
    processing: bool,
    cancel: Option<Arc<AtomicBool>>,
    stopped: bool,
    spinner_frame: usize,
    completed: usize,
    failed: usize,
    batch_total: usize,
    bytes_in: u64,
    bytes_out: u64,
    started_at: Option<Instant>,
    elapsed: Option<Duration>,
    last_output_dir: Option<PathBuf>,
}

impl Default for App {
    fn default() -> Self {
        let long_edge = load_long_edge();

        Self {
            files: Vec::new(),
            language: Language::load(),
            quality: load_quality(),
            long_edge,
            long_edge_input: long_edge.to_string(),
            long_edge_invalid: false,
            keep_metadata: load_keep_metadata(),
            output_base: None,
            folder_name: "web-ready".to_owned(),
            folder_error: None,
            notice: None,
            drop_tally: DropTally::default(),
            hovered: false,
            processing: false,
            cancel: None,
            stopped: false,
            spinner_frame: 0,
            completed: 0,
            failed: 0,
            batch_total: 0,
            bytes_in: 0,
            bytes_out: 0,
            started_at: None,
            elapsed: None,
            last_output_dir: None,
        }
    }
}

struct PhotoFile {
    path: PathBuf,
    status: FileStatus,
}

enum FileStatus {
    Pending,
    Working,
    Done(ProcessedImage),
    Failed(ProcessError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Notice {
    text: String,
    is_error: bool,
}

impl Notice {
    fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: false,
        }
    }

    fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
        }
    }
}

/// Counts what a drop added. Operating systems deliver one event per dropped
/// file, so events that arrive close together are summed into one notice.
#[derive(Debug, Default, Clone, Copy)]
struct DropTally {
    added: usize,
    skipped: usize,
    duplicates: usize,
    at: Option<Instant>,
}

#[derive(Debug, Clone)]
enum Message {
    FilesDropped(Vec<PathBuf>),
    HoverChanged(bool),
    Browse,
    ChooseOutput,
    FolderNameChanged(String),
    QualityChanged(u8),
    ResetQuality,
    LongEdgePreset(u32),
    LongEdgeTyped(String),
    KeepMetadataToggled(bool),
    SetLanguage(Language),
    Start,
    StartAgain,
    Cancel,
    FileStarted(usize),
    FileProcessed(usize, Result<ProcessedImage, ProcessError>),
    Finished,
    Tick,
    Clear,
    Remove(usize),
    OpenOutput,
    DismissNotice,
}

impl App {
    /// Starts the app with any files passed on the command line (for example
    /// photos dropped onto the program icon on Windows or Linux).
    fn boot() -> Self {
        let mut app = Self::default();
        let paths: Vec<PathBuf> = std::env::args_os()
            .skip(1)
            .map(PathBuf::from)
            .filter(|path| path.exists())
            .collect();
        app.add_paths(paths);
        app
    }

    fn options(&self) -> ResizeOptions {
        ResizeOptions {
            max_edge: self.long_edge,
            jpeg_quality: self.quality,
            keep_metadata: self.keep_metadata,
        }
    }

    /// The folder the next batch will be written to, if it can be resolved.
    fn planned_output_dir(&self) -> Option<PathBuf> {
        let base = self.output_base.as_ref()?;
        let folder = validate_folder_name(&self.folder_name).ok()?;
        Some(base.join(folder))
    }

    /// The files the next press of the resize button will process: everything
    /// not finished yet. Finished files are only redone on explicit request,
    /// since a second run writes numbered duplicates.
    fn files_to_process(&self) -> Vec<usize> {
        self.files
            .iter()
            .enumerate()
            .filter(|(_, file)| !matches!(file.status, FileStatus::Done(_)))
            .map(|(index, _)| index)
            .collect()
    }

    /// Settings changed, so earlier results no longer describe what the next
    /// batch will produce.
    fn mark_stale(&mut self) {
        if self.processing {
            return;
        }

        for file in &mut self.files {
            if !matches!(file.status, FileStatus::Pending) {
                file.status = FileStatus::Pending;
            }
        }
        self.elapsed = None;
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }

        if self.output_base.is_none() {
            self.output_base = output_base_for_drop(&paths);
        }

        let collected = collect_images(&paths);
        // Re-dropping a folder that already contains a resized batch should
        // not pull the resized copies back in.
        let output_dir = self
            .planned_output_dir()
            .map(|dir| dir.to_string_lossy().to_lowercase());
        let mut existing: HashSet<String> = self
            .files
            .iter()
            .map(|file| file.path.to_string_lossy().to_lowercase())
            .collect();

        let mut added = 0;
        let mut skipped = collected.skipped;
        let mut duplicates = 0;

        for path in collected.images {
            let in_output = path.parent().is_some_and(|parent| {
                output_dir.as_deref() == Some(parent.to_string_lossy().to_lowercase().as_str())
            });
            if in_output {
                skipped += 1;
                continue;
            }

            if !existing.insert(path.to_string_lossy().to_lowercase()) {
                duplicates += 1;
                continue;
            }

            self.files.push(PhotoFile {
                path,
                status: FileStatus::Pending,
            });
            added += 1;
        }

        let now = Instant::now();
        let recent = self
            .drop_tally
            .at
            .is_some_and(|at| now.duration_since(at) < Duration::from_millis(800));
        if !recent {
            self.drop_tally = DropTally::default();
        }
        self.drop_tally.added += added;
        self.drop_tally.skipped += skipped;
        self.drop_tally.duplicates += duplicates;
        self.drop_tally.at = Some(now);

        self.notice = drop_notice(self.language, &self.drop_tally);
    }

    /// Starts a batch with the unfinished files, or with every file when
    /// `again` is set.
    fn start(&mut self, again: bool) -> Task<Message> {
        let targets: Vec<usize> = if again {
            (0..self.files.len()).collect()
        } else {
            self.files_to_process()
        };

        if self.processing || targets.is_empty() || self.long_edge_invalid {
            return Task::none();
        }

        let folder_name = match validate_folder_name(&self.folder_name) {
            Ok(name) => name,
            Err(error) => {
                self.folder_error = Some(error);
                return Task::none();
            }
        };
        self.folder_error = None;

        let Some(base) = self.output_base.clone() else {
            self.notice = Some(Notice::error(self.language.choose_location_first()));
            return Task::none();
        };

        let output_dir = base.join(folder_name);

        if output_dir.exists() && !output_dir.is_dir() {
            self.notice = Some(Notice::error(
                self.language
                    .folder_exists(&output_dir.display().to_string()),
            ));
            return Task::none();
        }

        if let Err(error) = std::fs::create_dir_all(&output_dir) {
            self.notice = Some(Notice::error(self.language.folder_create_failed(
                &output_dir.display().to_string(),
                &error.to_string(),
            )));
            return Task::none();
        }

        let mut taken = HashSet::new();
        let jobs: Vec<Job> = targets
            .iter()
            .map(|&index| {
                let file = &self.files[index];
                let file_name = file
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "image".to_owned());

                Job {
                    index,
                    input: file.path.clone(),
                    output: unique_output_path(&output_dir, &file_name, &mut taken),
                }
            })
            .collect();

        for &index in &targets {
            self.files[index].status = FileStatus::Pending;
        }

        let cancel = Arc::new(AtomicBool::new(false));

        self.processing = true;
        self.cancel = Some(cancel.clone());
        self.stopped = false;
        self.completed = 0;
        self.failed = 0;
        self.bytes_in = 0;
        self.bytes_out = 0;
        self.batch_total = jobs.len();
        self.started_at = Some(Instant::now());
        self.elapsed = None;
        self.last_output_dir = Some(output_dir);
        self.notice = None;

        let options = self.options();
        let (sender, receiver) = unbounded();

        // Decoding and resizing happen on rayon's pool, so the UI thread stays
        // free to paint progress while a large batch is processed. `par_bridge`
        // hands out jobs roughly in list order, so progress reads top to bottom.
        std::thread::spawn(move || {
            use rayon::prelude::*;

            jobs.into_iter().par_bridge().for_each(|job| {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }

                let _ = sender.unbounded_send(Message::FileStarted(job.index));

                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    process_image(&job.input, &job.output, &options)
                }))
                .unwrap_or(Err(ProcessError::Panic));

                let _ = sender.unbounded_send(Message::FileProcessed(job.index, result));
            });

            let _ = sender.unbounded_send(Message::Finished);
        });

        Task::stream(receiver)
    }

    fn finish(&mut self) {
        if !self.processing {
            return;
        }

        self.processing = false;
        self.elapsed = self.started_at.take().map(|started| started.elapsed());
        self.stopped = self
            .cancel
            .take()
            .is_some_and(|cancel| cancel.load(Ordering::Relaxed))
            && self.completed < self.batch_total;

        // This only matters if the worker thread died unexpectedly.
        for file in &mut self.files {
            if matches!(file.status, FileStatus::Working) {
                self.failed += 1;
                self.completed += 1;
                file.status = FileStatus::Failed(ProcessError::Panic);
            }
        }
    }
}

/// Describes the outcome of a drop, or `None` when there is nothing to say.
fn drop_notice(language: Language, tally: &DropTally) -> Option<Notice> {
    match (tally.added, tally.skipped, tally.duplicates) {
        (0, 0, 0) => None,
        (0, 0, _) => Some(Notice::info(language.already_in_list())),
        (0, _, _) => Some(Notice::error(language.no_supported_images())),
        (added, skipped, _) if skipped > 0 => {
            Some(Notice::info(language.added_skipped(added, skipped)))
        }
        _ => None,
    }
}

/// Estimates the time left from the average time per finished image.
fn estimate_remaining(elapsed: Duration, done: usize, total: usize) -> Option<Duration> {
    if done == 0 || done >= total {
        return None;
    }

    let per_image = elapsed.as_secs_f64() / done as f64;
    Some(Duration::from_secs_f64(per_image * (total - done) as f64))
}

#[derive(Debug)]
struct Job {
    index: usize,
    input: PathBuf,
    output: PathBuf,
}

fn output_base_for_drop(paths: &[PathBuf]) -> Option<PathBuf> {
    let first = paths.first()?;

    first
        .parent()
        .map(Path::to_path_buf)
        .or_else(|| std::env::current_dir().ok())
}

fn update(app: &mut App, message: Message) -> Task<Message> {
    match message {
        Message::FilesDropped(paths) => {
            app.hovered = false;
            app.add_paths(paths);
        }
        Message::HoverChanged(hovered) => {
            app.hovered = hovered;
        }
        Message::Browse => {
            let picked = rfd::FileDialog::new()
                .set_title(app.language.add_photos_title())
                .add_filter(
                    app.language.images_filter(),
                    &[
                        "jpg", "jpeg", "png", "webp", "tif", "tiff", "bmp", "ico", "tga", "qoi",
                        "dds", "hdr", "ff", "pnm", "pbm", "pgm", "ppm", "pam", "gif",
                    ],
                )
                .pick_files();

            if let Some(paths) = picked {
                app.drop_tally = DropTally::default();
                app.add_paths(paths);
            }
        }
        Message::ChooseOutput => {
            if app.processing {
                return Task::none();
            }

            let mut dialog = rfd::FileDialog::new().set_title(app.language.choose_output_title());

            if let Some(base) = &app.output_base {
                dialog = dialog.set_directory(base);
            }

            if let Some(folder) = dialog.pick_folder() {
                app.output_base = Some(folder);
                app.notice = None;
                app.mark_stale();
            }
        }
        Message::FolderNameChanged(name) => {
            if !app.processing {
                app.folder_name = name;
                app.folder_error = None;
                app.mark_stale();
            }
        }
        Message::QualityChanged(quality) => {
            let quality = quality.clamp(1, 100);
            if !app.processing && app.quality != quality {
                app.quality = quality;
                save_quality(quality);
                app.mark_stale();
            }
        }
        Message::ResetQuality => {
            if !app.processing && app.quality != JPEG_QUALITY {
                app.quality = JPEG_QUALITY;
                save_quality(JPEG_QUALITY);
                app.mark_stale();
            }
        }
        Message::LongEdgePreset(edge) => {
            if !app.processing {
                app.long_edge_input = edge.to_string();
                app.long_edge_invalid = false;
                if app.long_edge != edge {
                    app.long_edge = edge;
                    save_long_edge(edge);
                    app.mark_stale();
                }
            }
        }
        Message::LongEdgeTyped(input) => {
            if !app.processing {
                match parse_long_edge(&input) {
                    Some(edge) => {
                        app.long_edge_invalid = false;
                        if app.long_edge != edge {
                            app.long_edge = edge;
                            save_long_edge(edge);
                            app.mark_stale();
                        }
                    }
                    None => app.long_edge_invalid = true,
                }
                app.long_edge_input = input;
            }
        }
        Message::KeepMetadataToggled(keep) => {
            if !app.processing && app.keep_metadata != keep {
                app.keep_metadata = keep;
                save_keep_metadata(keep);
                app.mark_stale();
            }
        }
        Message::SetLanguage(language) => {
            if app.language != language {
                app.language = language;
                language.save();
            }
        }
        Message::Start => return app.start(false),
        Message::StartAgain => return app.start(true),
        Message::Cancel => {
            if let Some(cancel) = &app.cancel {
                cancel.store(true, Ordering::Relaxed);
            }
        }
        Message::FileStarted(index) => {
            if let Some(file) = app.files.get_mut(index) {
                file.status = FileStatus::Working;
            }
        }
        Message::FileProcessed(index, result) => {
            match &result {
                Ok(processed) => {
                    app.bytes_in += processed.source_bytes;
                    app.bytes_out += processed.output_bytes;
                }
                Err(_) => app.failed += 1,
            }
            app.completed += 1;

            if let Some(file) = app.files.get_mut(index) {
                file.status = match result {
                    Ok(processed) => FileStatus::Done(processed),
                    Err(error) => FileStatus::Failed(error),
                };
            }
        }
        Message::Finished => app.finish(),
        Message::Tick => {
            if app.processing {
                app.spinner_frame = (app.spinner_frame + 1) % SPINNER_FRAMES.len();
            }
        }
        Message::Clear => {
            if !app.processing {
                app.files.clear();
                app.completed = 0;
                app.failed = 0;
                app.batch_total = 0;
                app.elapsed = None;
                app.notice = None;
                app.folder_error = None;
            }
        }
        Message::Remove(index) => {
            if !app.processing && index < app.files.len() {
                app.files.remove(index);
                if app.files.is_empty() {
                    app.elapsed = None;
                }
            }
        }
        Message::OpenOutput => {
            if let Some(directory) = &app.last_output_dir {
                reveal_in_file_manager(directory);
            }
        }
        Message::DismissNotice => {
            app.notice = None;
        }
    }

    Task::none()
}

fn subscription(app: &App) -> Subscription<Message> {
    let events = iced::event::listen_with(|event, status, _window| match event {
        iced::Event::Window(window::Event::FileDropped(path)) => {
            Some(Message::FilesDropped(vec![path]))
        }
        iced::Event::Window(window::Event::FileHovered(_)) => Some(Message::HoverChanged(true)),
        iced::Event::Window(window::Event::FilesHoveredLeft) => Some(Message::HoverChanged(false)),
        iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            shortcut(&key, modifiers, status)
        }
        _ => None,
    });

    if app.processing {
        Subscription::batch([events, ticker()])
    } else {
        events
    }
}

/// Keyboard shortcuts. `command()` is Cmd on macOS and Ctrl elsewhere.
fn shortcut(
    key: &keyboard::Key,
    modifiers: keyboard::Modifiers,
    status: iced::event::Status,
) -> Option<Message> {
    use keyboard::key::Named;

    match key.as_ref() {
        keyboard::Key::Character(character)
            if modifiers.command() && character.eq_ignore_ascii_case("o") =>
        {
            Some(Message::Browse)
        }
        keyboard::Key::Named(Named::Enter) if modifiers.command() => Some(Message::Start),
        keyboard::Key::Named(Named::Escape) if status == iced::event::Status::Ignored => {
            Some(Message::Cancel)
        }
        _ => None,
    }
}

fn ticker() -> Subscription<Message> {
    Subscription::run(|| {
        let (sender, receiver) = unbounded();

        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(100));

            if sender.unbounded_send(Message::Tick).is_err() {
                break;
            }
        });

        receiver
    })
}

fn reveal_in_file_manager(path: &Path) {
    #[cfg(target_os = "windows")]
    let _ = Command::new("explorer").arg(path).spawn();

    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(path).spawn();

    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = Command::new("xdg-open").arg(path).spawn();
}

// ---------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------

fn view(app: &App) -> Element<'_, Message> {
    let body = row![main_pane(app), sidebar(app)]
        .spacing(20)
        .width(Length::Fill)
        .height(Length::Fill);

    column![
        header(app),
        container(body)
            .padding(24)
            .width(Length::Fill)
            .height(Length::Fill),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// An uppercase, bold heading (iced cannot letter-space, so case and weight
/// carry the website's tracked-out label style).
fn label<'a>(content: &str) -> iced::widget::Text<'a> {
    text(content.to_uppercase())
        .size(11)
        .font(BOLD)
        .color(STONE_900)
}

/// A small, muted uppercase sub-label.
fn sub_label<'a>(content: &str) -> iced::widget::Text<'a> {
    text(content.to_uppercase())
        .size(9)
        .font(BOLD)
        .color(STONE_400)
}

/// Body and help text.
fn help<'a>(content: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(content).size(12).color(STONE_500)
}

fn divider<'a>(color: Color) -> Element<'a, Message> {
    container(Space::new())
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(move |_theme| solid(color))
        .into()
}

fn icon(name: &str, size: f32, color: Color) -> Element<'static, Message> {
    fa_icon_solid::<Theme>(name).size(size).color(color).into()
}

/// A stone-900 square with a white line icon, as on the website.
fn icon_tile(name: &str, edge: f32, icon_size: f32) -> Element<'static, Message> {
    container(icon(name, icon_size, WHITE))
        .width(Length::Fixed(edge))
        .height(Length::Fixed(edge))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(|_theme| solid(STONE_900))
        .into()
}

fn status_dot(color: Color) -> Element<'static, Message> {
    container(Space::new())
        .width(Length::Fixed(7.0))
        .height(Length::Fixed(7.0))
        .style(move |_theme| container::Style {
            background: Some(color.into()),
            border: Border {
                radius: 3.5.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

fn with_tooltip<'a>(
    content: impl Into<Element<'a, Message>>,
    hint: &'a str,
    position: tooltip::Position,
) -> Element<'a, Message> {
    tooltip(
        content,
        container(text(hint).size(11).color(WHITE))
            .padding([5, 8])
            .style(|_theme| solid(STONE_900)),
        position,
    )
    .gap(6)
    .into()
}

fn icon_button(
    name: &'static str,
    hint: &'static str,
    message: Message,
) -> Element<'static, Message> {
    with_tooltip(
        button(icon(name, 11.0, STONE_400))
            .on_press(message)
            .padding([6, 8])
            .style(ghost_button),
        hint,
        tooltip::Position::Top,
    )
}

fn text_button<'a>(
    content: &str,
    message: Option<Message>,
    style: fn(&Theme, button::Status) -> button::Style,
) -> button::Button<'a, Message> {
    button(
        text(content.to_uppercase())
            .size(10)
            .font(BOLD)
            .width(Length::Fill)
            .center(),
    )
    .on_press_maybe(message)
    .padding([12, 16])
    .style(style)
}

const SPINNER_FRAMES: [&str; 4] = ["◐", "◓", "◑", "◒"];

fn spinning(frame: usize, size: f32, color: Color) -> Element<'static, Message> {
    container(
        text(SPINNER_FRAMES[frame % SPINNER_FRAMES.len()])
            .size(size)
            .color(color),
    )
    .width(Length::Fixed(size))
    .height(Length::Fixed(size))
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .into()
}

/// A two-segment language switch: flag and language code, with the active
/// language filled in near-black like the website's buttons. Shared with
/// collage-editor.
fn language_switch(current: Language) -> Element<'static, Message> {
    let segment = |language: Language,
                   handle: &'static LazyLock<ImageHandle>,
                   code: &'static str,
                   hint: &'static str| {
        let selected = current == language;

        with_tooltip(
            button(
                row![
                    iced::widget::image((**handle).clone())
                        .width(Length::Fixed(18.0))
                        .height(Length::Fixed(12.0))
                        .opacity(if selected { 1.0_f32 } else { 0.55 }),
                    text(code).size(9).font(BOLD),
                ]
                .spacing(7)
                .align_y(Alignment::Center),
            )
            .on_press(Message::SetLanguage(language))
            .padding([7, 10])
            .style(language_segment_style(selected)),
            hint,
            tooltip::Position::Bottom,
        )
    };

    container(
        row![
            segment(Language::English, &FLAG_EN_HANDLE, "EN", current.english()),
            segment(Language::Swedish, &FLAG_SV_HANDLE, "SV", current.swedish()),
        ]
        .spacing(0),
    )
    .padding(1)
    .style(|_theme| container::Style {
        background: Some(WHITE.into()),
        border: square_border(STONE_200),
        ..container::Style::default()
    })
    .into()
}

fn header(app: &App) -> Element<'_, Message> {
    let language = app.language;

    let bar = row![
        icon_tile("up-right-and-down-left-from-center", 40.0, 16.0),
        column![
            label(language.title()).size(13),
            sub_label(language.subtitle()),
        ]
        .spacing(4),
        Space::new().width(Length::Fill),
        language_switch(language),
    ]
    .spacing(14)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    column![
        container(bar)
            .padding([16, 24])
            .width(Length::Fill)
            .style(|_theme| solid(WHITE)),
        divider(STONE_200),
    ]
    .into()
}

fn main_pane(app: &App) -> Element<'_, Message> {
    let mut content = column![]
        .spacing(16)
        .width(Length::Fill)
        .height(Length::Fill);

    if let Some(notice) = &app.notice {
        content = content.push(notice_view(app.language, notice));
    }

    content = content.push(drop_zone(app));

    if !app.files.is_empty() {
        content = content.push(file_list(app));
    }

    content.into()
}

fn notice_view<'a>(language: Language, notice: &'a Notice) -> Element<'a, Message> {
    let is_error = notice.is_error;

    container(
        row![
            text(&notice.text)
                .size(12)
                .color(if is_error { RED } else { STONE_900 })
                .width(Length::Fill),
            icon_button("xmark", language.dismiss(), Message::DismissNotice),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .padding([8, 16])
    .width(Length::Fill)
    .style(move |_theme| container::Style {
        background: Some((if is_error { RED_50 } else { WHITE }).into()),
        border: Border {
            color: if is_error { RED_200 } else { STONE_200 },
            width: 1.0,
            radius: 0.0.into(),
        },
        ..container::Style::default()
    })
    .into()
}

fn drop_zone(app: &App) -> Element<'_, Message> {
    let language = app.language;

    let heading = if app.hovered {
        language.drop_hover()
    } else if app.files.is_empty() {
        language.drop_idle()
    } else {
        language.drop_more()
    };

    let content: Element<'_, Message> = if app.files.is_empty() {
        container(
            column![
                icon_tile("images", 56.0, 22.0),
                Space::new().height(Length::Fixed(10.0)),
                label(heading).size(13),
                sub_label(&language.shortcut_hint()),
                Space::new().height(Length::Fixed(4.0)),
                help(language.drop_hint_empty()).center(),
            ]
            .spacing(6)
            .max_width(420)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .into()
    } else {
        row![
            icon_tile("images", 40.0, 16.0),
            column![label(heading), help(language.drop_hint_more()).size(11)].spacing(4),
        ]
        .spacing(16)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into()
    };

    button(content)
        .on_press(Message::Browse)
        .width(Length::Fill)
        .height(if app.files.is_empty() {
            Length::Fill
        } else {
            Length::Shrink
        })
        .padding(20)
        .style(drop_zone_style(app.hovered))
        .into()
}

fn file_list(app: &App) -> Element<'_, Message> {
    let language = app.language;
    let done = app
        .files
        .iter()
        .filter(|file| matches!(file.status, FileStatus::Done(_)))
        .count();
    let failed = app
        .files
        .iter()
        .filter(|file| matches!(file.status, FileStatus::Failed(_)))
        .count();

    let summary = if app.processing {
        language.finished_count(app.completed, app.batch_total)
    } else if failed > 0 {
        language.ready_failed(done, failed)
    } else if done > 0 {
        language.ready(done)
    } else {
        language.images_count(app.files.len())
    };

    let mut heading = row![
        column![label(language.batch()), sub_label(&summary)].spacing(4),
        Space::new().width(Length::Fill),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    if !app.processing {
        heading = heading.push(icon_button("trash", language.clear_batch(), Message::Clear));
    }

    let mut rows = column![].width(Length::Fill);
    for (index, file) in app.files.iter().enumerate() {
        if index > 0 {
            rows = rows.push(divider(STONE_100));
        }
        rows = rows.push(file_row(app, index, file));
    }

    let list = scroll_area(rows);

    container(
        column![
            container(heading).padding([14, 20]).width(Length::Fill),
            divider(STONE_100),
            list,
        ]
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(card_style)
    .into()
}

fn file_row<'a>(app: &'a App, index: usize, file: &'a PhotoFile) -> Element<'a, Message> {
    let language = app.language;
    let name = file
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| file.path.display().to_string());

    let (detail, detail_color) = match &file.status {
        FileStatus::Pending if app.processing => (language.queued().to_owned(), STONE_400),
        FileStatus::Pending => (
            file.path
                .parent()
                .and_then(Path::file_name)
                .map(|parent| language.waiting_in(&parent.to_string_lossy()))
                .unwrap_or_else(|| language.waiting().to_owned()),
            STONE_400,
        ),
        FileStatus::Working => (language.working().to_owned(), STONE_500),
        FileStatus::Done(processed) => (
            format!(
                "{} × {} → {} × {} · {} → {}",
                processed.source_width,
                processed.source_height,
                processed.width,
                processed.height,
                format_bytes(processed.source_bytes),
                format_bytes(processed.output_bytes)
            ),
            STONE_500,
        ),
        FileStatus::Failed(error) => (language.process_error(error), RED),
    };

    let marker = match &file.status {
        FileStatus::Pending => status_dot(STONE_300),
        FileStatus::Working => spinning(app.spinner_frame, 12.0, STONE_500),
        FileStatus::Done(_) => status_dot(EMERALD),
        FileStatus::Failed(_) => status_dot(RED),
    };

    let mut line = row![
        container(marker)
            .width(Length::Fixed(12.0))
            .align_x(Alignment::Center),
        column![
            text(name).size(13).color(STONE_900),
            text(detail).size(11).color(detail_color),
        ]
        .spacing(2)
        .width(Length::Fill),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    if !app.processing {
        line = line.push(icon_button(
            "xmark",
            language.remove(),
            Message::Remove(index),
        ));
    }

    container(line).padding([9, 14]).width(Length::Fill).into()
}

fn sidebar(app: &App) -> Element<'_, Message> {
    // The per-batch choice (where to save) comes first; the remembered
    // output settings follow.
    let settings = column![
        destination_section(app),
        divider(STONE_100),
        long_edge_section(app),
        divider(STONE_100),
        quality_section(app),
        divider(STONE_100),
        metadata_section(app),
    ]
    .spacing(14)
    .width(Length::Fill);

    container(
        column![
            scroll_area(container(settings).padding([18, 22])),
            divider(STONE_100),
            container(actions(app))
                .padding([16, 22])
                .width(Length::Fill),
        ]
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fixed(SIDEBAR_WIDTH))
    .height(Length::Fill)
    .style(card_style)
    .into()
}

/// A vertically scrolling area with a thin, square scrollbar.
fn scroll_area<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    scrollable(content)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(4)
                .scroller_width(4)
                .margin(2),
        ))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(scrollable_style)
        .into()
}

fn section_heading<'a>(title: &str, hint: &str) -> Element<'a, Message> {
    column![label(title), sub_label(hint)].spacing(4).into()
}

fn long_edge_section(app: &App) -> Element<'_, Message> {
    let language = app.language;
    let editable = !app.processing;

    let presets = row(LONG_EDGE_PRESETS.iter().map(|&edge| {
        button(text(edge.to_string()).size(11).font(BOLD).center())
            .on_press_maybe(editable.then_some(Message::LongEdgePreset(edge)))
            .width(Length::Fill)
            .padding([7, 0])
            .style(chip_style(app.long_edge == edge && !app.long_edge_invalid))
            .into()
    }))
    .spacing(6)
    .width(Length::Fill);

    let mut section = column![
        section_heading(language.long_edge(), language.long_edge_hint()),
        presets,
        text_input(language.custom_edge_placeholder(), &app.long_edge_input)
            .on_input_maybe(editable.then_some(Message::LongEdgeTyped))
            .padding([8, 10])
            .size(13)
            .style(text_input_style),
    ]
    .spacing(10);

    if app.long_edge_invalid {
        section = section.push(text(language.long_edge_invalid()).size(11).color(RED));
    }

    section.into()
}

fn quality_section(app: &App) -> Element<'_, Message> {
    let language = app.language;

    column![
        row![
            container(section_heading(language.quality(), language.quality_hint()))
                .width(Length::Fill),
            text(app.quality.to_string())
                .size(13)
                .font(BOLD)
                .color(STONE_900),
            icon_button(
                "arrow-rotate-left",
                language.reset_quality(),
                Message::ResetQuality,
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        slider(1..=100, app.quality, Message::QualityChanged)
            .step(1)
            .width(Length::Fill)
            .style(slider_style),
    ]
    .spacing(10)
    .into()
}

fn metadata_section(app: &App) -> Element<'_, Message> {
    let language = app.language;

    column![
        label(language.metadata()),
        checkbox(app.keep_metadata)
            .label(language.keep_metadata())
            .on_toggle_maybe((!app.processing).then_some(Message::KeepMetadataToggled))
            .size(14)
            .text_size(12)
            .spacing(10)
            .style(checkbox_style),
        help(language.metadata_hint()).size(11),
    ]
    .spacing(10)
    .into()
}

fn destination_section(app: &App) -> Element<'_, Message> {
    let language = app.language;
    let editable = !app.processing;

    let location = match (&app.output_base, validate_folder_name(&app.folder_name)) {
        (Some(base), Ok(folder)) => base.join(folder).display().to_string(),
        (Some(base), Err(_)) => base.display().to_string(),
        (None, _) => language.no_location().to_owned(),
    };

    let mut section = column![
        row![
            container(label(language.save_to())).width(Length::Fill),
            button(text(language.choose().to_uppercase()).size(9).font(BOLD))
                .on_press_maybe(editable.then_some(Message::ChooseOutput))
                .padding([6, 10])
                .style(secondary_button),
        ]
        .align_y(Alignment::Center),
        // Paths have few spaces, so allow breaks anywhere instead of overflowing.
        help(location)
            .size(11)
            .wrapping(text::Wrapping::WordOrGlyph),
        Space::new().height(Length::Fixed(2.0)),
        sub_label(language.folder_name()),
        text_input(language.folder_placeholder(), &app.folder_name)
            .on_input_maybe(editable.then_some(Message::FolderNameChanged))
            .on_submit(Message::Start)
            .padding([8, 10])
            .size(13)
            .style(text_input_style),
    ]
    .spacing(8);

    if let Some(error) = app.folder_error {
        section = section.push(text(language.folder_error(error)).size(11).color(RED));
    }

    section.into()
}

fn actions(app: &App) -> Element<'_, Message> {
    let language = app.language;

    if app.processing {
        let fraction = if app.batch_total == 0 {
            0.0
        } else {
            app.completed as f32 / app.batch_total as f32
        };
        let cancelling = app
            .cancel
            .as_ref()
            .is_some_and(|cancel| cancel.load(Ordering::Relaxed));

        let time_left = app
            .started_at
            .and_then(|started| {
                estimate_remaining(started.elapsed(), app.completed, app.batch_total)
            })
            .map(|left| language.time_left(left.as_secs().max(1)))
            .unwrap_or_default();

        return column![
            row![
                spinning(app.spinner_frame, 12.0, STONE_500),
                sub_label(&language.progress(app.completed, app.batch_total)),
                Space::new().width(Length::Fill),
                sub_label(&format!("{}%", (fraction * 100.0).round() as u32)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            progress_bar(0.0..=1.0, fraction)
                .girth(3)
                .style(progress_bar_style),
            help(time_left).size(11),
            text_button(
                if cancelling {
                    language.cancelling()
                } else {
                    language.cancel()
                },
                (!cancelling).then_some(Message::Cancel),
                secondary_button,
            )
            .width(Length::Fill),
        ]
        .spacing(10)
        .into();
    }

    let mut content = column![].spacing(10).width(Length::Fill);

    if let Some(elapsed) = app.elapsed {
        let (dot, headline) = if app.stopped {
            (STONE_400, language.stopped(app.completed, app.batch_total))
        } else {
            (
                if app.failed > 0 { RED } else { EMERALD },
                language.finished(app.batch_total, elapsed.as_secs_f32()),
            )
        };

        let mut summary = column![row![status_dot(dot), label(&headline).size(10)]
            .spacing(8)
            .align_y(Alignment::Center)]
        .spacing(4);

        if app.bytes_in > 0 {
            summary = summary.push(
                help(
                    language.size_change(&format_bytes(app.bytes_in), &format_bytes(app.bytes_out)),
                )
                .size(11),
            );
        }
        if app.failed > 0 {
            summary = summary.push(text(language.failed_count(app.failed)).size(11).color(RED));
        }

        content = content.push(summary);
    }

    let all_done = !app.files.is_empty()
        && app
            .files
            .iter()
            .all(|file| matches!(file.status, FileStatus::Done(_)));
    let can_open = app.elapsed.is_some() && app.last_output_dir.is_some();

    if all_done && can_open {
        // Everything is finished: opening the folder is the natural next step,
        // and running again (which would write numbered duplicates) becomes
        // the secondary action.
        content = content
            .push(
                text_button(
                    language.open_folder(),
                    Some(Message::OpenOutput),
                    primary_button,
                )
                .width(Length::Fill),
            )
            .push(
                text_button(
                    language.resize_again(),
                    (!app.long_edge_invalid).then_some(Message::StartAgain),
                    secondary_button,
                )
                .width(Length::Fill),
            );
        return content.into();
    }

    let count = app.files_to_process().len();
    let can_start = count > 0 && !app.long_edge_invalid;
    let start_label = if count == 0 {
        language.resize_images().to_owned()
    } else {
        language.resize_n(count)
    };

    content = content.push(
        text_button(
            &start_label,
            can_start.then_some(Message::Start),
            primary_button,
        )
        .width(Length::Fill),
    );

    if can_open {
        content = content.push(
            text_button(
                language.open_folder(),
                Some(Message::OpenOutput),
                secondary_button,
            )
            .width(Length::Fill),
        );
    }

    content.into()
}

// ---------------------------------------------------------------------------
// Styling
// ---------------------------------------------------------------------------

fn app_theme() -> Theme {
    Theme::custom(
        "Photo Resizer",
        theme::Palette {
            background: STONE_100,
            text: STONE_900,
            primary: STONE_900,
            success: EMERALD,
            warning: AMBER,
            danger: RED,
        },
    )
}

fn square_border(color: Color) -> Border {
    Border {
        color,
        width: 1.0,
        radius: 0.0.into(),
    }
}

fn solid(color: Color) -> container::Style {
    container::Style {
        background: Some(color.into()),
        ..container::Style::default()
    }
}

fn card_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(WHITE.into()),
        border: square_border(STONE_200),
        ..container::Style::default()
    }
}

fn primary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (background, text_color) = match status {
        button::Status::Active => (STONE_900, WHITE),
        button::Status::Hovered | button::Status::Pressed => (STONE_800, WHITE),
        button::Status::Disabled => (STONE_200, STONE_400),
    };

    button::Style {
        background: Some(background.into()),
        text_color,
        border: square_border(background),
        ..button::Style::default()
    }
}

fn secondary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (border, text_color) = match status {
        button::Status::Active => (STONE_200, STONE_900),
        button::Status::Hovered | button::Status::Pressed => (STONE_400, STONE_900),
        button::Status::Disabled => (STONE_100, STONE_400),
    };

    button::Style {
        background: Some(WHITE.into()),
        text_color,
        border: square_border(border),
        ..button::Style::default()
    }
}

fn ghost_button(_theme: &Theme, status: button::Status) -> button::Style {
    button::Style {
        background: match status {
            button::Status::Hovered | button::Status::Pressed => Some(STONE_100.into()),
            _ => None,
        },
        text_color: STONE_500,
        border: square_border(Color::TRANSPARENT),
        ..button::Style::default()
    }
}

fn chip_style(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (background, border, text_color) = match (selected, status) {
            (true, button::Status::Disabled) => (STONE_400, STONE_400, WHITE),
            (true, _) => (STONE_900, STONE_900, WHITE),
            (false, button::Status::Hovered | button::Status::Pressed) => {
                (WHITE, STONE_400, STONE_900)
            }
            (false, button::Status::Disabled) => (WHITE, STONE_100, STONE_400),
            (false, button::Status::Active) => (WHITE, STONE_200, STONE_900),
        };

        button::Style {
            background: Some(background.into()),
            text_color,
            border: square_border(border),
            ..button::Style::default()
        }
    }
}

fn drop_zone_style(dragging: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (background, border) = if dragging {
            (STONE_50, STONE_900)
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => (WHITE, STONE_400),
                _ => (WHITE, STONE_200),
            }
        };

        button::Style {
            background: Some(background.into()),
            text_color: STONE_900,
            border: square_border(border),
            ..button::Style::default()
        }
    }
}

fn language_segment_style(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (background, text_color) = if selected {
            (STONE_900, WHITE)
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => (STONE_100, STONE_900),
                _ => (WHITE, STONE_400),
            }
        };

        button::Style {
            background: Some(background.into()),
            text_color,
            border: square_border(Color::TRANSPARENT),
            ..button::Style::default()
        }
    }
}

fn text_input_style(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let border = match status {
        text_input::Status::Focused { .. } => STONE_900,
        text_input::Status::Hovered => STONE_400,
        text_input::Status::Active => STONE_200,
        text_input::Status::Disabled => STONE_100,
    };

    text_input::Style {
        background: (if matches!(status, text_input::Status::Disabled) {
            STONE_50
        } else {
            WHITE
        })
        .into(),
        border: square_border(border),
        icon: STONE_400,
        placeholder: STONE_400,
        value: STONE_900,
        selection: STONE_200,
    }
}

fn progress_bar_style(_theme: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: STONE_100.into(),
        bar: STONE_900.into(),
        border: square_border(Color::TRANSPARENT),
    }
}

fn slider_style(_theme: &Theme, status: slider::Status) -> slider::Style {
    let handle = match status {
        slider::Status::Active => STONE_900,
        slider::Status::Hovered | slider::Status::Dragged => STONE_800,
    };

    slider::Style {
        rail: slider::Rail {
            backgrounds: (STONE_900.into(), STONE_200.into()),
            width: 2.0,
            border: square_border(Color::TRANSPARENT),
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Rectangle {
                width: 8,
                border_radius: 0.0.into(),
            },
            background: handle.into(),
            border_width: 2.0,
            border_color: WHITE,
        },
    }
}

fn checkbox_style(_theme: &Theme, status: checkbox::Status) -> checkbox::Style {
    let (checked, hovered, disabled) = match status {
        checkbox::Status::Active { is_checked } => (is_checked, false, false),
        checkbox::Status::Hovered { is_checked } => (is_checked, true, false),
        checkbox::Status::Disabled { is_checked } => (is_checked, false, true),
    };

    let fill = if disabled { STONE_400 } else { STONE_900 };
    let border = match (checked, hovered, disabled) {
        (true, _, _) => fill,
        (false, true, _) => STONE_400,
        (false, false, true) => STONE_100,
        (false, false, false) => STONE_300,
    };

    checkbox::Style {
        background: (if checked { fill } else { WHITE }).into(),
        icon_color: WHITE,
        border: square_border(border),
        text_color: Some(if disabled { STONE_400 } else { STONE_900 }),
    }
}

fn scrollable_style(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = scrollable::default(theme, status);
    let active = matches!(
        status,
        scrollable::Status::Dragged { .. }
            | scrollable::Status::Hovered {
                is_vertical_scrollbar_hovered: true,
                ..
            }
    );

    let rail = scrollable::Rail {
        background: None,
        border: square_border(Color::TRANSPARENT),
        scroller: scrollable::Scroller {
            background: (if active { STONE_500 } else { STONE_300 }).into(),
            border: square_border(Color::TRANSPARENT),
        },
    };

    style.container = container::Style::default();
    style.vertical_rail = rail;
    style.horizontal_rail = rail;
    style
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_time_left_from_average() {
        assert_eq!(
            estimate_remaining(Duration::from_secs(10), 5, 20),
            Some(Duration::from_secs(30))
        );
        assert_eq!(estimate_remaining(Duration::from_secs(10), 0, 20), None);
        assert_eq!(estimate_remaining(Duration::from_secs(10), 20, 20), None);
    }

    #[test]
    fn drop_notices_describe_the_whole_drop() {
        let tally = |added, skipped, duplicates| DropTally {
            added,
            skipped,
            duplicates,
            at: None,
        };
        let language = Language::English;

        assert_eq!(drop_notice(language, &tally(3, 0, 0)), None);
        assert_eq!(
            drop_notice(language, &tally(0, 0, 2)),
            Some(Notice::info(language.already_in_list()))
        );
        assert!(drop_notice(language, &tally(0, 1, 2)).unwrap().is_error);
        assert_eq!(
            drop_notice(language, &tally(2, 1, 0)),
            Some(Notice::info(language.added_skipped(2, 1)))
        );
    }

    #[test]
    fn only_unfinished_files_are_processed_again() {
        let mut app = App::default();
        let done = ProcessedImage {
            source_width: 10,
            source_height: 10,
            width: 10,
            height: 10,
            source_bytes: 1,
            output_bytes: 1,
        };
        app.files = vec![
            PhotoFile {
                path: PathBuf::from("a.jpg"),
                status: FileStatus::Done(done.clone()),
            },
            PhotoFile {
                path: PathBuf::from("b.jpg"),
                status: FileStatus::Pending,
            },
            PhotoFile {
                path: PathBuf::from("c.jpg"),
                status: FileStatus::Failed(ProcessError::Panic),
            },
        ];
        assert_eq!(app.files_to_process(), vec![1, 2]);

        app.files[1].status = FileStatus::Done(done.clone());
        app.files[2].status = FileStatus::Done(done);
        assert!(
            app.files_to_process().is_empty(),
            "a finished batch is not redone by accident"
        );
        assert_eq!(app.start(false).units(), 0);
        assert!(!app.processing);

        app.mark_stale();
        assert!(app
            .files
            .iter()
            .all(|file| matches!(file.status, FileStatus::Pending)));
    }
}

//! Translation strings and the small set of persisted user preferences.

use std::fs;
use std::path::PathBuf;

use crate::processing::{
    FolderNameError, ProcessError, DEFAULT_LONG_EDGE, JPEG_QUALITY, MAX_LONG_EDGE, MIN_LONG_EDGE,
};

const CONFIG_DIR: &str = "photo-resizer";
const CONFIG_FILE: &str = "settings.conf";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    English,
    Swedish,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Swedish => "sv",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_lowercase().as_str() {
            "en" | "english" => Some(Self::English),
            "sv" | "svenska" | "swedish" => Some(Self::Swedish),
            _ => None,
        }
    }

    pub fn load() -> Self {
        read_setting("language")
            .and_then(|code| Self::from_code(&code))
            .unwrap_or(Self::English)
    }

    pub fn save(self) {
        write_setting("language", self.code());
    }

    pub fn title(self) -> &'static str {
        "Photo Resizer"
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::English => "Resize photos for delivery",
            Self::Swedish => "Ändra storlek inför leverans",
        }
    }

    pub fn drop_hover(self) -> &'static str {
        match self {
            Self::English => "Let go to add these photos",
            Self::Swedish => "Släpp för att lägga till bilderna",
        }
    }

    pub fn drop_idle(self) -> &'static str {
        match self {
            Self::English => "Drop your photos here",
            Self::Swedish => "Släpp dina bilder här",
        }
    }

    pub fn drop_more(self) -> &'static str {
        match self {
            Self::English => "Drop more photos",
            Self::Swedish => "Släpp fler bilder",
        }
    }

    pub fn drop_hint_empty(self) -> &'static str {
        match self {
            Self::English => "Drag in photos or whole folders, or click to browse. JPG, PNG, WebP, TIFF and more.",
            Self::Swedish => "Dra in bilder eller hela mappar, eller klicka för att bläddra. JPG, PNG, WebP, TIFF med flera.",
        }
    }

    pub fn drop_hint_more(self) -> &'static str {
        match self {
            Self::English => "Drag in more files or folders at any time, or click to browse.",
            Self::Swedish => {
                "Dra in fler filer eller mappar när som helst, eller klicka för att bläddra."
            }
        }
    }

    pub fn batch(self) -> &'static str {
        match self {
            Self::English => "Photos",
            Self::Swedish => "Bilder",
        }
    }

    pub fn finished_count(self, done: usize, total: usize) -> String {
        match self {
            Self::English => format!("{done} of {total} finished"),
            Self::Swedish => format!("{done} av {total} klara"),
        }
    }

    pub fn clear_batch(self) -> &'static str {
        match self {
            Self::English => "Clear batch",
            Self::Swedish => "Rensa batchen",
        }
    }

    pub fn waiting(self) -> &'static str {
        match self {
            Self::English => "Waiting",
            Self::Swedish => "Väntar",
        }
    }

    pub fn waiting_in(self, parent: &str) -> String {
        match self {
            Self::English => format!("{parent} · waiting"),
            Self::Swedish => format!("{parent} · väntar"),
        }
    }

    pub fn working(self) -> &'static str {
        match self {
            Self::English => "Resizing…",
            Self::Swedish => "Ändrar storlek…",
        }
    }

    pub fn open_folder(self) -> &'static str {
        match self {
            Self::English => "Open folder",
            Self::Swedish => "Öppna mappen",
        }
    }

    pub fn dismiss(self) -> &'static str {
        match self {
            Self::English => "Dismiss",
            Self::Swedish => "Stäng",
        }
    }

    pub fn save_to(self) -> &'static str {
        match self {
            Self::English => "Save to",
            Self::Swedish => "Spara i",
        }
    }

    pub fn no_location(self) -> &'static str {
        match self {
            Self::English => "No location selected yet",
            Self::Swedish => "Ingen plats vald ännu",
        }
    }

    pub fn choose(self) -> &'static str {
        match self {
            Self::English => "Choose…",
            Self::Swedish => "Välj…",
        }
    }

    pub fn folder_placeholder(self) -> &'static str {
        match self {
            Self::English => "Folder name",
            Self::Swedish => "Mappnamn",
        }
    }

    pub fn quality(self) -> &'static str {
        match self {
            Self::English => "JPEG quality",
            Self::Swedish => "JPEG-kvalitet",
        }
    }

    pub fn reset_quality(self) -> &'static str {
        match self {
            Self::English => "Reset quality",
            Self::Swedish => "Återställ kvaliteten",
        }
    }

    pub fn resize_images(self) -> &'static str {
        match self {
            Self::English => "Resize images",
            Self::Swedish => "Ändra storlek",
        }
    }

    pub fn long_edge(self) -> &'static str {
        match self {
            Self::English => "Long edge",
            Self::Swedish => "Långsida",
        }
    }

    pub fn long_edge_hint(self) -> &'static str {
        match self {
            Self::English => "Pixels · photos are never enlarged",
            Self::Swedish => "Pixlar · bilder förstoras aldrig",
        }
    }

    pub fn custom_edge_placeholder(self) -> &'static str {
        match self {
            Self::English => "Custom size in px",
            Self::Swedish => "Egen storlek i px",
        }
    }

    pub fn long_edge_invalid(self) -> String {
        match self {
            Self::English => format!("Enter a size from {MIN_LONG_EDGE} to {MAX_LONG_EDGE} px."),
            Self::Swedish => {
                format!("Ange en storlek från {MIN_LONG_EDGE} till {MAX_LONG_EDGE} px.")
            }
        }
    }

    pub fn quality_hint(self) -> &'static str {
        match self {
            Self::English => "Used when a JPEG is re-encoded",
            Self::Swedish => "Används när en JPEG kodas om",
        }
    }

    pub fn metadata(self) -> &'static str {
        match self {
            Self::English => "Metadata",
            Self::Swedish => "Metadata",
        }
    }

    pub fn keep_metadata(self) -> &'static str {
        match self {
            Self::English => "Keep EXIF (camera, capture date, copyright)",
            Self::Swedish => "Behåll EXIF (kamera, datum, upphovsrätt)",
        }
    }

    pub fn metadata_hint(self) -> &'static str {
        match self {
            Self::English => "Turn off to remove camera details and GPS location before sending. The colour profile is always kept.",
            Self::Swedish => "Stäng av för att ta bort kamerainformation och GPS-position innan du skickar. Färgprofilen behålls alltid.",
        }
    }

    pub fn folder_name(self) -> &'static str {
        match self {
            Self::English => "Folder name",
            Self::Swedish => "Mappnamn",
        }
    }

    pub fn resize_again(self) -> &'static str {
        match self {
            Self::English => "Resize all again",
            Self::Swedish => "Ändra storlek på alla igen",
        }
    }

    pub fn cancel(self) -> &'static str {
        match self {
            Self::English => "Cancel",
            Self::Swedish => "Avbryt",
        }
    }

    pub fn cancelling(self) -> &'static str {
        match self {
            Self::English => "Stopping…",
            Self::Swedish => "Avbryter…",
        }
    }

    pub fn remove(self) -> &'static str {
        match self {
            Self::English => "Remove from list",
            Self::Swedish => "Ta bort från listan",
        }
    }

    pub fn queued(self) -> &'static str {
        match self {
            Self::English => "Queued",
            Self::Swedish => "I kö",
        }
    }

    pub fn shortcut_hint(self) -> String {
        let command = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl+"
        };
        match self {
            Self::English => format!("{command}O to add photos · {command}Enter to resize"),
            Self::Swedish => format!("{command}O lägger till bilder · {command}Enter startar"),
        }
    }

    pub fn time_left(self, seconds: u64) -> String {
        match (self, seconds) {
            (Self::English, 0..=59) => format!("About {seconds} s left"),
            (Self::English, _) => format!("About {} min left", seconds.div_ceil(60)),
            (Self::Swedish, 0..=59) => format!("Cirka {seconds} s kvar"),
            (Self::Swedish, _) => format!("Cirka {} min kvar", seconds.div_ceil(60)),
        }
    }

    pub fn stopped(self, done: usize, total: usize) -> String {
        match self {
            Self::English => format!("Stopped after {done} of {total} images"),
            Self::Swedish => format!("Avbröts efter {done} av {total} bilder"),
        }
    }

    pub fn size_change(self, before: &str, after: &str) -> String {
        match self {
            Self::English => format!("{before} → {after} in total"),
            Self::Swedish => format!("{before} → {after} totalt"),
        }
    }

    pub fn english(self) -> &'static str {
        "English"
    }

    pub fn swedish(self) -> &'static str {
        "Svenska"
    }

    pub fn add_photos_title(self) -> &'static str {
        match self {
            Self::English => "Add photos",
            Self::Swedish => "Lägg till bilder",
        }
    }

    pub fn images_filter(self) -> &'static str {
        match self {
            Self::English => "Images",
            Self::Swedish => "Bilder",
        }
    }

    pub fn choose_output_title(self) -> &'static str {
        match self {
            Self::English => "Choose where to save the new folder",
            Self::Swedish => "Välj var den nya mappen ska sparas",
        }
    }

    pub fn images_count(self, count: usize) -> String {
        match self {
            Self::English => format!("{count} image{}", plural_en(count)),
            Self::Swedish => format!("{count} bild{}", plural_sv(count)),
        }
    }

    pub fn resize_n(self, count: usize) -> String {
        match self {
            Self::English => format!("Resize {count} image{}", plural_en(count)),
            Self::Swedish => format!("Ändra storlek på {count} bild{}", plural_sv(count)),
        }
    }

    pub fn progress(self, done: usize, total: usize) -> String {
        match self {
            Self::English => format!("Resizing {done} of {total} images…"),
            Self::Swedish => format!("Ändrar storlek på {done} av {total} bilder…"),
        }
    }

    pub fn finished(self, count: usize, seconds: f32) -> String {
        match self {
            Self::English => format!(
                "Finished {count} image{} in {seconds:.1}s",
                plural_en(count)
            ),
            Self::Swedish => format!(
                "Klart med {count} bild{} på {} s",
                plural_sv(count),
                format!("{seconds:.1}").replace('.', ",")
            ),
        }
    }

    pub fn failed_count(self, count: usize) -> String {
        match self {
            Self::English => format!("{count} failed"),
            Self::Swedish => format!("{count} misslyckades"),
        }
    }

    pub fn ready_failed(self, ready: usize, failed: usize) -> String {
        match self {
            Self::English => format!("{ready} ready · {failed} failed"),
            Self::Swedish => format!("{ready} klara · {failed} misslyckade"),
        }
    }

    pub fn ready(self, count: usize) -> String {
        match self {
            Self::English => format!("{count} ready"),
            Self::Swedish => format!("{count} klara"),
        }
    }

    pub fn added_skipped(self, added: usize, skipped: usize) -> String {
        match self {
            Self::English => format!(
                "Added {added} image{}. Skipped {skipped} unsupported or unreadable item{}.",
                plural_en(added),
                plural_en(skipped)
            ),
            Self::Swedish => format!(
                "Lade till {added} bild{}. Hoppade över {skipped} objekt som inte stöds eller inte kunde läsas.",
                plural_sv(added)
            ),
        }
    }

    pub fn no_supported_images(self) -> &'static str {
        match self {
            Self::English => "No supported images were found. Try JPG, PNG, WebP, TIFF, BMP, or another raster format.",
            Self::Swedish => "Inga bilder som stöds hittades. Prova JPG, PNG, WebP, TIFF, BMP eller ett annat rasterformat.",
        }
    }

    pub fn already_in_list(self) -> &'static str {
        match self {
            Self::English => "Those files are already in the list.",
            Self::Swedish => "Filerna finns redan i listan.",
        }
    }

    pub fn choose_location_first(self) -> &'static str {
        match self {
            Self::English => "Choose where the new folder should be created first.",
            Self::Swedish => "Välj först var den nya mappen ska skapas.",
        }
    }

    pub fn folder_exists(self, path: &str) -> String {
        match self {
            Self::English => {
                format!("“{path}” already exists as a file. Pick another folder name.")
            }
            Self::Swedish => format!("”{path}” finns redan som en fil. Välj ett annat mappnamn."),
        }
    }

    pub fn folder_create_failed(self, path: &str, error: &str) -> String {
        match self {
            Self::English => format!("Could not create “{path}”: {error}"),
            Self::Swedish => format!("Kunde inte skapa ”{path}”: {error}"),
        }
    }

    pub fn folder_error(self, error: FolderNameError) -> &'static str {
        match (self, error) {
            (Self::English, FolderNameError::Empty) => "Enter a folder name.",
            (Self::English, FolderNameError::NotAllowed) => "That name is not allowed.",
            (Self::English, FolderNameError::InvalidCharacters) => {
                r#"Folder names cannot contain < > : " / \ | ? *"#
            }
            (Self::English, FolderNameError::TrailingDotOrSpace) => {
                "Folder names cannot end with a dot or a space."
            }
            (Self::English, FolderNameError::TooLong) => {
                "Use a shorter folder name (120 characters or fewer)."
            }
            (Self::English, FolderNameError::Reserved) => {
                "That name is reserved by Windows. Pick another one."
            }
            (Self::Swedish, FolderNameError::Empty) => "Ange ett mappnamn.",
            (Self::Swedish, FolderNameError::NotAllowed) => "Det namnet är inte tillåtet.",
            (Self::Swedish, FolderNameError::InvalidCharacters) => {
                r#"Mappnamn får inte innehålla < > : " / \ | ? *"#
            }
            (Self::Swedish, FolderNameError::TrailingDotOrSpace) => {
                "Mappnamn får inte sluta med en punkt eller ett mellanslag."
            }
            (Self::Swedish, FolderNameError::TooLong) => {
                "Använd ett kortare mappnamn (högst 120 tecken)."
            }
            (Self::Swedish, FolderNameError::Reserved) => {
                "Namnet är reserverat av Windows. Välj ett annat."
            }
        }
    }

    pub fn process_error(self, error: &ProcessError) -> String {
        match self {
            Self::English => match error {
                ProcessError::Open(detail) => format!("Could not open the file: {detail}"),
                ProcessError::Read(detail) => format!("Could not read the file: {detail}"),
                ProcessError::Unsupported => "Unsupported image format.".to_owned(),
                ProcessError::Gif => "GIFs are not resized because doing so would drop their animation. Export a PNG or JPEG first.".to_owned(),
                ProcessError::Decode(detail) => format!("Could not decode the image: {detail}"),
                ProcessError::Copy(detail) => format!("Could not copy the image to the output folder: {detail}"),
                ProcessError::Encode(detail) => format!("Could not save the image: {detail}"),
                ProcessError::Panic => "Unexpected error while processing this image.".to_owned(),
            },
            Self::Swedish => match error {
                ProcessError::Open(detail) => format!("Kunde inte öppna filen: {detail}"),
                ProcessError::Read(detail) => format!("Kunde inte läsa filen: {detail}"),
                ProcessError::Unsupported => "Bildformatet stöds inte.".to_owned(),
                ProcessError::Gif => "GIF-bilder ändras inte eftersom animeringen då skulle försvinna. Exportera som PNG eller JPEG först.".to_owned(),
                ProcessError::Decode(detail) => format!("Kunde inte avkoda bilden: {detail}"),
                ProcessError::Copy(detail) => format!("Kunde inte kopiera bilden till utmappen: {detail}"),
                ProcessError::Encode(detail) => format!("Kunde inte spara bilden: {detail}"),
                ProcessError::Panic => "Oväntat fel när bilden bearbetades.".to_owned(),
            },
        }
    }
}

/// Loads the remembered JPEG quality, falling back to the default.
pub fn load_quality() -> u8 {
    read_setting("quality")
        .and_then(|value| value.parse::<u8>().ok())
        .map(|quality| quality.clamp(1, 100))
        .unwrap_or(JPEG_QUALITY)
}

/// Remembers the chosen JPEG quality without disturbing other settings.
pub fn save_quality(quality: u8) {
    write_setting("quality", &quality.clamp(1, 100).to_string());
}

/// Loads the remembered long edge, falling back to the default.
pub fn load_long_edge() -> u32 {
    read_setting("long_edge")
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|edge| (MIN_LONG_EDGE..=MAX_LONG_EDGE).contains(edge))
        .unwrap_or(DEFAULT_LONG_EDGE)
}

pub fn save_long_edge(edge: u32) {
    write_setting("long_edge", &edge.to_string());
}

/// Loads whether EXIF metadata is kept (on unless turned off).
pub fn load_keep_metadata() -> bool {
    read_setting("keep_metadata").is_none_or(|value| value != "false")
}

pub fn save_keep_metadata(keep: bool) {
    write_setting("keep_metadata", if keep { "true" } else { "false" });
}

fn read_setting(key: &str) -> Option<String> {
    let contents = fs::read_to_string(config_path()?).ok()?;
    parse_setting(&contents, key)
}

fn parse_setting(contents: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}=");
    contents
        .lines()
        .find_map(|line| line.trim().strip_prefix(&prefix))
        .map(|value| value.trim().to_owned())
}

fn write_setting(key: &str, value: &str) {
    let Some(path) = config_path() else {
        return;
    };

    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let mut lines: Vec<String> = fs::read_to_string(&path)
        .map(|contents| contents.lines().map(str::to_owned).collect())
        .unwrap_or_default();

    let prefix = format!("{key}=");
    let mut replaced = false;
    lines.retain_mut(|line| {
        if line.trim_start().starts_with(&prefix) {
            if replaced {
                return false;
            }

            *line = format!("{key}={value}");
            replaced = true;
        }

        true
    });

    if !replaced {
        lines.push(format!("{key}={value}"));
    }

    let mut contents = lines.join("\n");
    contents.push('\n');
    let _ = fs::write(path, contents);
}

fn plural_en(count: usize) -> &'static str {
    if count == 1 {
        ""
    } else {
        "s"
    }
}

fn plural_sv(count: usize) -> &'static str {
    if count == 1 {
        ""
    } else {
        "er"
    }
}

fn config_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(|base| PathBuf::from(base).join(CONFIG_DIR).join(CONFIG_FILE))
    }

    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|base| {
            PathBuf::from(base)
                .join("Library")
                .join("Application Support")
                .join(CONFIG_DIR)
                .join(CONFIG_FILE)
        })
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|base| PathBuf::from(base).join(".config")))
            .map(|base| base.join(CONFIG_DIR).join(CONFIG_FILE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_codes() {
        assert_eq!(Language::from_code("en"), Some(Language::English));
        assert_eq!(Language::from_code("SV"), Some(Language::Swedish));
        assert_eq!(Language::from_code("de"), None);
    }

    #[test]
    fn parses_settings_lines() {
        let contents = "language=sv\nquality=85\nlong_edge=2560\nkeep_metadata=false\n";
        assert_eq!(parse_setting(contents, "language").as_deref(), Some("sv"));
        assert_eq!(parse_setting(contents, "quality").as_deref(), Some("85"));
        assert_eq!(
            parse_setting(contents, "keep_metadata").as_deref(),
            Some("false")
        );
        assert_eq!(parse_setting(contents, "missing"), None);
    }

    #[test]
    fn formats_time_left() {
        assert_eq!(Language::English.time_left(12), "About 12 s left");
        assert_eq!(Language::English.time_left(61), "About 2 min left");
        assert_eq!(Language::Swedish.time_left(120), "Cirka 2 min kvar");
    }

    #[test]
    fn formats_swedish_plurals() {
        assert_eq!(Language::Swedish.images_count(1), "1 bild");
        assert_eq!(Language::Swedish.images_count(3), "3 bilder");
        assert_eq!(
            Language::Swedish.finished(2, 1.25),
            "Klart med 2 bilder på 1,2 s"
        );
    }
}

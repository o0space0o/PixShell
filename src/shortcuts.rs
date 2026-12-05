use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const HEADER: &str = "PixShell shortcuts 1";
const MAX_SETTINGS_BYTES: u64 = 2048;
const MINUS: u16 = 0xbd;
const PLUS: u16 = 0xbb;
const NUMPAD_MINUS: u16 = 0x6d;
const NUMPAD_PLUS: u16 = 0x6b;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum Action {
    Right,
    Left,
    Up,
    Down,
    Forward,
    Backward,
    PitchUp,
    PitchDown,
    YawRight,
    YawLeft,
    RollClockwise,
    RollCounterclockwise,
    Boost,
    Cruise,
    Journey,
    Slower,
    Faster,
    Reset,
    Menu,
    Guide,
    Exit,
}

impl Action {
    pub(crate) const ALL: [Self; 21] = [
        Self::Right,
        Self::Left,
        Self::Up,
        Self::Down,
        Self::Forward,
        Self::Backward,
        Self::PitchUp,
        Self::PitchDown,
        Self::YawRight,
        Self::YawLeft,
        Self::RollClockwise,
        Self::RollCounterclockwise,
        Self::Boost,
        Self::Cruise,
        Self::Journey,
        Self::Slower,
        Self::Faster,
        Self::Reset,
        Self::Menu,
        Self::Guide,
        Self::Exit,
    ];

    pub(crate) const fn bit(self) -> u32 {
        1 << (self as u8)
    }

    pub(crate) const fn is_flight(self) -> bool {
        self.bit() <= Self::Cruise.bit()
    }

    pub(crate) const fn name(self) -> &'static str {
        self.definition().1
    }

    const fn definition(self) -> (&'static str, &'static str, u16) {
        match self {
            Self::Right => ("right", "Move right", 0x44),
            Self::Left => ("left", "Move left", 0x41),
            Self::Up => ("up", "Move up", 0x45),
            Self::Down => ("down", "Move down", 0x51),
            Self::Forward => ("forward", "Move forward", 0x57),
            Self::Backward => ("backward", "Move backward", 0x53),
            Self::PitchUp => ("pitch-up", "Look up", 0x26),
            Self::PitchDown => ("pitch-down", "Look down", 0x28),
            Self::YawRight => ("yaw-right", "Look right", 0x27),
            Self::YawLeft => ("yaw-left", "Look left", 0x25),
            Self::RollClockwise => ("roll-clockwise", "Roll clockwise", 0x43),
            Self::RollCounterclockwise => ("roll-counterclockwise", "Roll counterclockwise", 0x5a),
            Self::Boost => ("boost", "Boost travel", 0x10),
            Self::Cruise => ("cruise", "Intergalactic speed", 0x11),
            Self::Journey => ("journey", "Start or stop journey", 0x4a),
            Self::Slower => ("slower", "Slow the journey", MINUS),
            Self::Faster => ("faster", "Speed up the journey", PLUS),
            Self::Reset => ("reset", "Reset flight", 0x24),
            Self::Menu => ("menu", "Open or close menu", 0x71),
            Self::Guide => ("guide", "Open the guide", 0x70),
            Self::Exit => ("exit", "Close PixShell", 0x1b),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Bindings {
    keys: [u16; Action::ALL.len()],
}

impl Default for Bindings {
    fn default() -> Self {
        Self {
            keys: Action::ALL.map(|action| action.definition().2),
        }
    }
}

#[derive(Debug)]
pub(crate) enum BindingError {
    Unsupported,
    Conflict(Action),
    Write(io::Error),
}

impl fmt::Display for BindingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => formatter.write_str("That key is reserved or unsupported."),
            Self::Conflict(action) => write!(formatter, "{} already uses that key.", action.name()),
            Self::Write(error) => write!(formatter, "Could not save your shortcuts. {error}"),
        }
    }
}

impl std::error::Error for BindingError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Write(error) => Some(error),
            _ => None,
        }
    }
}

impl Bindings {
    pub(crate) fn load() -> io::Result<Self> {
        Self::load_at(&settings_path()?)
    }

    pub(crate) fn action(&self, key: u16) -> Option<Action> {
        Action::ALL
            .into_iter()
            .find(|&action| self.key(action) == key || self.alias(action) == Some(key))
    }

    pub(crate) fn key_label(&self, action: Action) -> String {
        let label = key_label(self.key(action)).expect("stored key is validated");
        match self.alias(action) {
            Some(alias) => format!("{label} / {}", key_label(alias).unwrap()),
            None => label,
        }
    }

    pub(crate) fn rebind(&mut self, action: Action, key: u16) -> Result<(), BindingError> {
        self.rebind_at(&settings_path().map_err(BindingError::Write)?, action, key)
    }

    fn rebind_at(&mut self, path: &Path, action: Action, key: u16) -> Result<(), BindingError> {
        #[cfg(windows)]
        let _lock = lock_settings(path).map_err(BindingError::Write)?;
        let (current, repair) = match Self::load_at(path) {
            Ok(current) => (current, false),
            Err(error) if error.kind() == io::ErrorKind::InvalidData => (self.clone(), true),
            Err(error) => return Err(BindingError::Write(error)),
        };
        let updated = current.with_binding(action, key)?;
        if repair || updated != current {
            updated.save_at(path).map_err(BindingError::Write)?;
        }
        *self = updated;
        Ok(())
    }

    pub(crate) fn reset(&mut self) -> io::Result<()> {
        let path = settings_path()?;
        #[cfg(windows)]
        let _lock = lock_settings(&path)?;
        let defaults = Self::default();
        defaults.save_at(&path)?;
        *self = defaults;
        Ok(())
    }

    fn with_binding(&self, action: Action, key: u16) -> Result<Self, BindingError> {
        if key_label(key).is_none() {
            return Err(BindingError::Unsupported);
        }
        if let Some(other) = self.action(key).filter(|&other| other != action) {
            return Err(BindingError::Conflict(other));
        }
        let mut updated = self.clone();
        updated.keys[action as usize] = key;
        if let Some(other) = updated.alias(action).and_then(|alias| {
            Action::ALL
                .into_iter()
                .find(|&other| other != action && updated.key(other) == alias)
        }) {
            return Err(BindingError::Conflict(other));
        }
        Ok(updated)
    }

    fn key(&self, action: Action) -> u16 {
        self.keys[action as usize]
    }

    fn alias(&self, action: Action) -> Option<u16> {
        match (action, self.key(action)) {
            (Action::Slower, MINUS) => Some(NUMPAD_MINUS),
            (Action::Faster, PLUS) => Some(NUMPAD_PLUS),
            _ => None,
        }
    }

    fn load_at(path: &Path) -> io::Result<Self> {
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut data = String::new();
        file.take(MAX_SETTINGS_BYTES + 1)
            .read_to_string(&mut data)?;
        if data.len() as u64 > MAX_SETTINGS_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The PixShell shortcut file is larger than expected",
            ));
        }
        Self::parse(data.strip_prefix('\u{feff}').unwrap_or(&data))
    }

    fn parse(data: &str) -> io::Result<Self> {
        let mut lines = data.lines();
        let invalid =
            || io::Error::new(io::ErrorKind::InvalidData, "Invalid PixShell shortcut file");
        if lines.next() != Some(HEADER) {
            return Err(invalid());
        }
        let mut settings = Self::default();
        let mut seen = 0;
        for line in lines {
            let (id, value) = line.split_once('=').ok_or_else(invalid)?;
            let action = Action::ALL
                .into_iter()
                .find(|action| action.definition().0 == id)
                .ok_or_else(invalid)?;
            let key = value.parse::<u16>().map_err(|_| invalid())?;
            if seen & action.bit() != 0 || key_label(key).is_none() {
                return Err(invalid());
            }
            seen |= action.bit();
            settings.keys[action as usize] = key;
        }
        let mut claimed = [false; 256];
        for action in Action::ALL {
            for key in [Some(settings.key(action)), settings.alias(action)]
                .into_iter()
                .flatten()
            {
                if std::mem::replace(&mut claimed[usize::from(key)], true) {
                    return Err(invalid());
                }
            }
        }
        Ok(settings)
    }

    fn save_at(&self, path: &Path) -> io::Result<()> {
        static SAVE_SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let directory = path.parent().expect("settings path has a directory");
        fs::create_dir_all(directory)?;
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let sequence = SAVE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary = directory.join(format!(
            ".Shortcuts-{}-{timestamp}-{sequence}.tmp",
            std::process::id()
        ));
        let write = {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            (|| {
                writeln!(file, "{HEADER}")?;
                for action in Action::ALL {
                    writeln!(file, "{}={}", action.definition().0, self.key(action))?;
                }
                file.sync_all()
            })()
        };
        let saved = write.and_then(|()| fs::rename(&temporary, path));
        if saved.is_err() {
            let _ = fs::remove_file(temporary);
        }
        saved
    }
}

#[cfg(windows)]
fn lock_settings(path: &Path) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::time::Duration;

    const SHARING_VIOLATION: i32 = 32;
    fs::create_dir_all(path.parent().expect("settings path has a directory"))?;
    let lock = path.with_extension("lock");
    let mut options = OpenOptions::new();
    options
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0);
    for _ in 0..8 {
        match options.open(&lock) {
            Err(error) if error.raw_os_error() == Some(SHARING_VIOLATION) => {
                std::thread::sleep(Duration::from_millis(5));
            }
            result => return result,
        }
    }
    Err(io::Error::new(
        io::ErrorKind::WouldBlock,
        "Another PixShell window is saving shortcuts. Try again.",
    ))
}

fn settings_path() -> io::Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Local app data is unavailable"))?;
    Ok(PathBuf::from(local).join("PixShell").join("Shortcuts.txt"))
}

fn key_label(key: u16) -> Option<String> {
    let name = match key {
        0x08 => "Backspace",
        0x10 => "Shift",
        0x11 => "Ctrl",
        0x1b => "Esc",
        0x20 => "Space",
        0x21 => "Page Up",
        0x22 => "Page Down",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Left Arrow",
        0x26 => "Up Arrow",
        0x27 => "Right Arrow",
        0x28 => "Down Arrow",
        0x2d => "Insert",
        0x2e => "Delete",
        0x30..=0x39 | 0x41..=0x5a => return Some(char::from(key as u8).to_string()),
        0x60..=0x69 => return Some(format!("Num {}", key - 0x60)),
        NUMPAD_PLUS => "Num +",
        NUMPAD_MINUS => "Num -",
        // F10 invokes the system menu through WM_SYSKEYDOWN.
        0x70..=0x78 | 0x7a..=0x87 => return Some(format!("F{}", key - 0x6f)),
        MINUS => "-",
        PLUS => "=",
        _ => return None,
    };
    Some(name.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_keep_flight_controls_and_numpad_speed_aliases() {
        let defaults = Bindings::default();
        assert_eq!(defaults.action(0x57), Some(Action::Forward));
        assert_eq!(defaults.action(0x10), Some(Action::Boost));
        assert_eq!(defaults.action(0x11), Some(Action::Cruise));
        assert_eq!(defaults.action(NUMPAD_MINUS), Some(Action::Slower));
        assert_eq!(defaults.action(NUMPAD_PLUS), Some(Action::Faster));
        assert_eq!(defaults.key_label(Action::Faster), "= / Num +");
        assert!(Action::PitchDown.is_flight());
        assert!(!Action::Journey.is_flight());
    }

    #[test]
    fn configuration_rejects_reserved_keys_and_speed_alias_conflicts() {
        let defaults = Bindings::default();
        assert!(matches!(
            defaults.with_binding(Action::Menu, 0x09),
            Err(BindingError::Unsupported)
        ));
        assert!(matches!(
            defaults.with_binding(Action::Menu, NUMPAD_MINUS),
            Err(BindingError::Conflict(Action::Slower))
        ));
        let adjusted = defaults
            .with_binding(Action::Slower, 0x70 + 3)
            .unwrap()
            .with_binding(Action::Menu, NUMPAD_MINUS)
            .unwrap();
        assert!(matches!(
            adjusted.with_binding(Action::Slower, MINUS),
            Err(BindingError::Conflict(Action::Menu))
        ));
        assert_eq!(adjusted.action(NUMPAD_MINUS), Some(Action::Menu));
    }

    #[test]
    fn settings_round_trip_and_replace_existing_file() {
        let path = std::env::temp_dir().join(format!(
            "PixShell-shortcuts-{}-{}.txt",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let defaults = Bindings::default();
        let adjusted = defaults
            .with_binding(Action::Forward, 0x31)
            .unwrap()
            .with_binding(Action::Left, 0x57)
            .unwrap();
        adjusted.save_at(&path).unwrap();
        assert_eq!(Bindings::load_at(&path).unwrap(), adjusted);
        defaults.save_at(&path).unwrap();
        assert_eq!(Bindings::load_at(&path).unwrap(), defaults);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn settings_reject_duplicates_in_final_map_and_allow_swapping() {
        assert!(Bindings::parse("PixShell shortcuts 1\nforward=65\n").is_err());
        let settings = Bindings::parse("PixShell shortcuts 1\nforward=65\nleft=87\n").unwrap();
        assert_eq!(settings.action(0x41), Some(Action::Forward));
        assert_eq!(settings.action(0x57), Some(Action::Left));
    }

    #[test]
    fn stale_instances_preserve_independent_changes_and_detect_new_conflicts() {
        let path = std::env::temp_dir().join(format!(
            "PixShell-shared-shortcuts-{}-{}.txt",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut first = Bindings::default();
        let mut second = first.clone();
        first.rebind_at(&path, Action::Forward, 0x31).unwrap();
        assert!(matches!(
            second.rebind_at(&path, Action::Right, 0x31),
            Err(BindingError::Conflict(Action::Forward))
        ));
        second.rebind_at(&path, Action::Right, 0x32).unwrap();
        let persisted = Bindings::load_at(&path).unwrap();
        assert_eq!(persisted.action(0x31), Some(Action::Forward));
        assert_eq!(persisted.action(0x32), Some(Action::Right));
        assert_eq!(persisted, second);
        #[cfg(windows)]
        {
            let lock = lock_settings(&path).unwrap();
            assert!(matches!(
                second.rebind_at(&path, Action::Right, 0x33),
                Err(BindingError::Write(error)) if error.kind() == io::ErrorKind::WouldBlock
            ));
            assert_eq!(Bindings::load_at(&path).unwrap(), persisted);
            drop(lock);
        }
        fs::remove_file(path.with_extension("lock")).ok();
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn existing_bom_is_supported_and_oversized_settings_can_be_repaired() {
        let path = std::env::temp_dir().join(format!(
            "PixShell-shortcuts-encoding-{}-{}.txt",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::write(&path, "\u{feff}PixShell shortcuts 1\r\n").unwrap();
        let mut defaults = Bindings::load_at(&path).unwrap();
        assert_eq!(defaults, Bindings::default());
        fs::write(&path, vec![b'X'; MAX_SETTINGS_BYTES as usize + 1]).unwrap();
        assert!(matches!(
            Bindings::load_at(&path),
            Err(error) if error.kind() == io::ErrorKind::InvalidData
        ));
        defaults.rebind_at(&path, Action::Forward, 0x57).unwrap();
        assert_eq!(Bindings::load_at(&path).unwrap(), defaults);
        fs::remove_file(path.with_extension("lock")).ok();
        fs::remove_file(path).unwrap();
    }
}

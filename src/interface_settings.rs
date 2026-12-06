use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum InterfaceScale {
    Small,
    #[default]
    Standard,
    Large,
    Largest,
}

impl InterfaceScale {
    pub(crate) const fn percent(self) -> u16 {
        match self {
            Self::Small => 85,
            Self::Standard => 100,
            Self::Large => 125,
            Self::Largest => 150,
        }
    }

    pub(crate) const fn next(self) -> Self {
        match self {
            Self::Small => Self::Standard,
            Self::Standard => Self::Large,
            Self::Large => Self::Largest,
            Self::Largest => Self::Small,
        }
    }

    pub(crate) fn load() -> io::Result<Self> {
        Self::load_at(&settings_path("Display scale.txt")?)
    }

    pub(crate) fn save(self) -> io::Result<()> {
        self.save_at(&settings_path("Display scale.txt")?)
    }

    fn load_at(path: &Path) -> io::Result<Self> {
        let contents = read_setting(path)?;
        match contents.as_deref().map(str::trim).unwrap_or("100") {
            "85" => Ok(Self::Small),
            "100" => Ok(Self::Standard),
            "125" => Ok(Self::Large),
            "150" => Ok(Self::Largest),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unknown interface scale",
            )),
        }
    }

    fn save_at(self, path: &Path) -> io::Result<()> {
        write_setting(path, self.percent())
    }
}

const TRAVEL_SETTINGS: &str = "Travel optimization.txt";
const LEGACY_TRAVEL_SETTINGS: &str = "High-speed optimization.txt";

pub(crate) fn load_travel_optimization() -> io::Result<u8> {
    load_travel_optimization_at(
        &settings_path(TRAVEL_SETTINGS)?,
        &settings_path(LEGACY_TRAVEL_SETTINGS)?,
    )
}

pub(crate) fn save_travel_optimization(level: u8) -> io::Result<()> {
    write_setting(&settings_path(TRAVEL_SETTINGS)?, level.min(100))
}

fn load_travel_optimization_at(path: &Path, legacy: &Path) -> io::Result<u8> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "Travel optimization must be a percentage from 0 to 100",
        )
    };
    if let Some(contents) = read_setting(path)? {
        return contents
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|level| *level <= 100)
            .ok_or_else(invalid);
    }
    let contents = read_setting(legacy)?;
    match contents.as_deref().map(str::trim).unwrap_or("false") {
        "true" => Ok(50),
        "false" => Ok(0),
        _ => Err(invalid()),
    }
}

fn read_setting(path: &Path) -> io::Result<Option<String>> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut contents = String::new();
    file.take(32).read_to_string(&mut contents)?;
    Ok(Some(contents))
}

fn write_setting(path: &Path, value: impl std::fmt::Display) -> io::Result<()> {
    let directory = path.parent().expect("settings path has a directory");
    fs::create_dir_all(directory)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = directory.join(format!(".Setting-{}-{stamp}.tmp", std::process::id()));
    let result = {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        writeln!(file, "{value}").and_then(|()| file.sync_all())
    }
    .and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

fn settings_path(name: &str) -> io::Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Local app data is unavailable"))?;
    Ok(PathBuf::from(local).join("PixShell").join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interface_scale_defaults_cycles_and_replaces_the_saved_value() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "PixShell display test {} {stamp}.txt",
            std::process::id()
        ));
        let mut scale = InterfaceScale::load_at(&path).unwrap();
        for expected in [100, 125, 150, 85, 100] {
            assert_eq!(scale.percent(), expected);
            scale.save_at(&path).unwrap();
            assert_eq!(InterfaceScale::load_at(&path).unwrap(), scale);
            scale = scale.next();
        }
        fs::write(&path, "broken value").unwrap();
        assert_eq!(
            InterfaceScale::load_at(&path).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn travel_optimization_defaults_migrates_and_prefers_the_saved_level() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "PixShell travel test {} {stamp}.txt",
            std::process::id()
        ));
        let legacy = path.with_extension("legacy.txt");
        assert_eq!(load_travel_optimization_at(&path, &legacy).unwrap(), 0);
        write_setting(&legacy, false).unwrap();
        assert_eq!(load_travel_optimization_at(&path, &legacy).unwrap(), 0);
        write_setting(&legacy, true).unwrap();
        assert_eq!(load_travel_optimization_at(&path, &legacy).unwrap(), 50);
        write_setting(&path, 37).unwrap();
        assert_eq!(load_travel_optimization_at(&path, &legacy).unwrap(), 37);
        write_setting(&path, 100).unwrap();
        assert_eq!(load_travel_optimization_at(&path, &legacy).unwrap(), 100);
        write_setting(&path, 101).unwrap();
        assert_eq!(
            load_travel_optimization_at(&path, &legacy)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        fs::remove_file(path).unwrap();
        fs::remove_file(legacy).unwrap();
    }
}

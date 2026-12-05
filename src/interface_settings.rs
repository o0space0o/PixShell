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
        Self::load_at(&settings_path()?)
    }

    pub(crate) fn save(self) -> io::Result<()> {
        self.save_at(&settings_path()?)
    }

    fn load_at(path: &Path) -> io::Result<Self> {
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut contents = String::new();
        file.take(32).read_to_string(&mut contents)?;
        match contents.trim() {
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
        let directory = path
            .parent()
            .expect("display settings path has a directory");
        fs::create_dir_all(directory)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temporary = directory.join(format!(".Display-{}-{stamp}.tmp", std::process::id()));
        let result = {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            writeln!(file, "{}", self.percent()).and_then(|()| file.sync_all())
        }
        .and_then(|()| fs::rename(&temporary, path));
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
}

fn settings_path() -> io::Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Local app data is unavailable"))?;
    Ok(PathBuf::from(local)
        .join("PixShell")
        .join("Display scale.txt"))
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
}

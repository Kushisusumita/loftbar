//! Where Loftbar keeps its files.

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    /// Settings and the log live here.
    pub data: PathBuf,
    pub config: PathBuf,
    /// Pictures of the user's own that folders can wear, each kept once.
    pub pictures: PathBuf,
    /// Fonts fetched from Google Fonts, each file kept once.
    pub fonts: PathBuf,
    /// Where early builds kept what was deleted through them.
    pub old_trash: PathBuf,
    pub log: PathBuf,
    /// When the last quiet look for updates found nothing new.
    pub update_stamp: PathBuf,
    /// New panel folders are created here.
    pub home: PathBuf,
    /// The `--data-dir` this was resolved from, to hand on to a restarted instance.
    pub given: Option<PathBuf>,
}

impl Paths {
    /// With `--data-dir`, everything stays inside that directory: a portable set-up, and
    /// a way to try the application without touching the real profile.
    pub fn resolve(data_dir: Option<PathBuf>) -> Result<Self, String> {
        let env_dir = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
        let given = data_dir.clone();
        let (data, home) = match data_dir {
            Some(dir) if dir.is_absolute() => (dir.clone(), dir.join("Folders")),
            Some(_) => return Err("--data-dir needs an absolute path".to_owned()),
            None => {
                let local = env_dir("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
                let profile = env_dir("USERPROFILE").ok_or("USERPROFILE is not set")?;
                (local.join("Loftbar"), profile.join("Loftbar"))
            }
        };
        Ok(Self {
            config: data.join("config.toml"),
            pictures: data.join("icons"),
            fonts: data.join("fonts"),
            old_trash: data.join("trash"),
            log: data.join("loftbar.log"),
            update_stamp: data.join("update-check"),
            data,
            home,
            given,
        })
    }
}

/// Flag a freshly installed version is started with by the one it replaces.
pub const AFTER_UPDATE: &str = "--after-update";
/// Asks the copy that is running to save and leave; an uninstaller runs this first.
pub const QUIT: &str = "--quit";

/// What the command line asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub data_dir: Option<PathBuf>,
    /// Started by the version this one replaces: wait for it to leave instead of
    /// giving way to it.
    pub after_update: bool,
    /// Do not start: tell the running copy to leave, and wait until it has.
    pub quit: bool,
}

/// Parses the command line: `--data-dir <path>`, `--after-update` and `--quit`, each at
/// most once.
pub fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut parsed = Args::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-dir" if parsed.data_dir.is_none() => {
                parsed.data_dir = Some(PathBuf::from(args.next().ok_or("--data-dir needs a path")?));
            }
            AFTER_UPDATE if !parsed.after_update => parsed.after_update = true,
            QUIT if !parsed.quit => parsed.quit = true,
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<Args, String> {
        parse_args(list.iter().map(|a| (*a).to_owned()))
    }

    #[test]
    fn no_arguments_means_the_default_location() {
        assert_eq!(args(&[]), Ok(Args::default()));
    }

    #[test]
    fn a_data_directory_can_be_given() {
        assert_eq!(args(&["--data-dir", "D:\\Portable"]).map(|a| a.data_dir), Ok(Some(PathBuf::from("D:\\Portable"))));
    }

    #[test]
    fn a_restart_after_an_update_says_so_in_either_order() {
        assert_eq!(args(&[AFTER_UPDATE]), Ok(Args { after_update: true, ..Args::default() }));
        assert_eq!(args(&[QUIT]), Ok(Args { quit: true, ..Args::default() }));
        let both = Args { data_dir: Some("D:\\Portable".into()), after_update: true, quit: false };
        assert_eq!(args(&[AFTER_UPDATE, "--data-dir", "D:\\Portable"]), Ok(both.clone()));
        assert_eq!(args(&["--data-dir", "D:\\Portable", AFTER_UPDATE]), Ok(both));
    }

    #[test]
    fn anything_else_is_refused() {
        assert!(args(&["--data-dir"]).is_err());
        assert!(args(&["--data-dir", "a", "b"]).is_err());
        assert!(args(&["--data-dir", "a", "--data-dir", "b"]).is_err());
        assert!(args(&[AFTER_UPDATE, AFTER_UPDATE]).is_err());
        assert!(args(&["--help"]).is_err());
        assert!(args(&["D:\\Portable"]).is_err());
    }

    #[test]
    fn an_explicit_directory_holds_everything() {
        let paths = Paths::resolve(Some("D:\\Portable".into())).expect("absolute");
        assert_eq!(paths.config, PathBuf::from("D:\\Portable\\config.toml"));
        assert_eq!(paths.old_trash, PathBuf::from("D:\\Portable\\trash"));
        assert!(paths.home.starts_with("D:\\Portable") && paths.update_stamp.starts_with("D:\\Portable"));
        assert_eq!(paths.given, Some(PathBuf::from("D:\\Portable")));
    }

    #[test]
    fn a_relative_directory_is_refused() {
        assert!(Paths::resolve(Some("portable".into())).is_err());
    }

    #[test]
    fn by_default_data_goes_to_the_local_profile() {
        let paths = Paths::resolve(None).expect("the test runs in a user session");
        assert!(paths.data.ends_with("Loftbar") && paths.data.is_absolute());
        assert_ne!(paths.data, paths.home);
    }
}

//! What this copy of Glyphs is, how it is replaced by a new version and how it is taken off the computer.
use std::path::{Path, PathBuf};

/// Only what can be fetched again, or everything.
pub struct Data {
    pub settings: PathBuf,
    pub heavy: PathBuf,
}

#[cfg(windows)]
mod here {
    use super::*;
    use std::process::{Command, Stdio};

    /// The program that removes it, which is this one with another word.
    pub struct Home(PathBuf);

    impl Home {
        /// None for one that is only being tried out.
        pub fn find() -> Option<Home> {
            let me = std::env::current_exe().ok()?;
            me.with_file_name("installed.txt").exists().then_some(Home(me))
        }
        /// The one for Windows has no name of its own.
        pub fn file(&self) -> String {
            String::new()
        }
        pub fn by_hand(&self) -> bool {
            false
        }
        /// What starts with the computer.
        pub fn program(&self) -> &Path {
            &self.0
        }

        /// Without a window. It closes this Glyphs and starts the new one.
        pub fn replace(&self, installer: &Path, shown: bool, log: &Path) -> Result<(), String> {
            let mut c = Command::new(installer);
            c.args(["--quiet", if shown { "--again=shown" } else { "--again=hidden" }, &format!("--log={}", log.display())]);
            // Not from inside the folder that it is about to replace.
            c.current_dir(std::env::temp_dir()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            let s = c.spawn().and_then(|mut c| c.wait()).map_err(|e| e.to_string())?;
            if s.success() { Ok(()) } else { Err(format!("The installer ended with {s}.")) }
        }

        /// It asks once more, also about the settings, and closes Glyphs only after a yes.
        pub fn remove(&self, _: bool, _: &Data) -> Result<(), String> {
            // Otherwise its window would come up behind the settings.
            super::super::shell::let_forward(u32::MAX);
            // Not from inside the folder that it is about to take away.
            if Command::new(&self.0).arg("--uninstall").current_dir(std::env::temp_dir()).spawn().is_err() {
                super::super::pc::open("ms-settings:appsfeatures")?;
            }
            Ok(())
        }
    }
}

/// macOS and Linux have no installer of ours: there it is dragged to the programs, is one file (AppImage) or one folder,
/// or belongs to the system's own list of programs (deb, rpm, pacman).
#[cfg(unix)]
mod here {
    use super::*;
    use crate::{app::HIDDEN, app::shell, mind::js::re};
    use std::{
        fs,
        os::unix::{fs::PermissionsExt, process::CommandExt},
        process::{Command, Stdio},
        time::Duration,
    };

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Kind {
        Mac,
        AppImage,
        Folder,
        /// Those that the system installs and removes itself.
        Deb,
        Rpm,
        Pacman,
    }

    impl Kind {
        fn of(word: &str) -> Option<Kind> {
            Some(match word {
                "folder" => Kind::Folder,
                "deb" => Kind::Deb,
                "rpm" => Kind::Rpm,
                "pacman" => Kind::Pacman,
                _ => return None,
            })
        }
        /// How it is added and dropped.
        fn listed(self) -> Option<(&'static [&'static str], &'static [&'static str])> {
            Some(match self {
                Kind::Deb => (&["dpkg", "-i"], &["dpkg", "-r", "glyphs"]),
                // Its fingerprint has been checked already, and there is no signature that rpm would know.
                Kind::Rpm => (&["rpm", "-U", "--nosignature"], &["rpm", "-e", "glyphs"]),
                Kind::Pacman => (&["pacman", "-U", "--noconfirm"], &["pacman", "-R", "--noconfirm", "glyphs"]),
                _ => return None,
            })
        }
    }

    #[derive(Debug, PartialEq)]
    pub struct Home {
        pub kind: Kind,
        /// The app, the file, or the program that the package put there.
        pub path: PathBuf,
    }

    /// `word` is what stands in the file that scripts/pack.mjs puts beside it.
    pub fn of(mac: bool, exe: &Path, image: Option<&Path>, word: Option<&str>) -> Option<Home> {
        if mac {
            let text = exe.to_str()?;
            let path = text.split_once(".app/Contents/MacOS/")?.0;
            // Opened from the disk image, or put aside by macOS because it was never moved out of the downloads.
            return (!path.starts_with("/Volumes/") && !path.contains("/AppTranslocation/")).then(|| Home { kind: Kind::Mac, path: format!("{path}.app").into() });
        }
        if let Some(i) = image.filter(|i| i.is_absolute()) {
            return Some(Home { kind: Kind::AppImage, path: i.into() });
        }
        let system = Path::new("/opt/Glyphs/Glyphs");
        // Up to 0.19.0 there was only the package for Debian, and no word beside it.
        let kind = Kind::of(word.unwrap_or(if exe == system { "deb" } else { "" }).trim())?;
        if kind == Kind::Folder {
            return Some(Home { kind, path: exe.with_file_name("glyphs") });
        }
        (exe == system).then(|| Home { kind, path: "/usr/bin/glyphs".into() })
    }

    /// Waits until this app is gone, then does the rest. Everything it needs comes as an argument, so nothing has to be quoted.
    fn after(script: &str, args: &[&str]) -> Result<(), String> {
        const WAIT: &str = "pid=$1; shift; i=0; while kill -0 \"$pid\" 2>/dev/null; do i=$((i+1)); [ $i -gt 300 ] && exit 1; sleep 0.1; done\n";
        let mut c = Command::new("/bin/sh");
        c.arg("-c").arg(format!("{WAIT}{script}")).arg("glyphs").arg(std::process::id().to_string()).args(args);
        c.current_dir(std::env::temp_dir()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
        c.spawn().map(drop).map_err(|e| e.to_string())
    }

    fn run(program: &str, args: &[&str]) -> Result<String, String> {
        let o = Command::new(program).args(args).stdin(Stdio::null()).output().map_err(|e| format!("{program}: {e}"))?;
        if o.status.success() { Ok(String::from_utf8_lossy(&o.stdout).into_owned()) } else { Err(String::from_utf8_lossy(&o.stderr).trim().to_owned()) }
    }

    /// Puts the new one in the place of the old one, or the old one back when that fails.
    pub const SWAP: &str = r#"
new=$1; old=$2; log=$3; shift 3
rm -rf "$old.before"
if mv "$old" "$old.before" && mv "$new" "$old"; then rm -rf "$old.before"
else [ -e "$old" ] || mv "$old.before" "$old"; echo "The new version could not be put in its place." > "$log"; fi
"#;
    /// What macOS allowed was allowed to the old version. Without a certificate the new one is a stranger to it, and the
    /// switches would stay on in System Settings without doing anything. So Glyphs gives its own back, and macOS asks anew.
    const ASK_ANEW: &str = r#"rm -rf "$(dirname "$new")"
[ -e "$log" ] || for what in Accessibility ListenEvent PostEvent ScreenCapture Microphone; do /usr/bin/tccutil reset $what app.glyphs.desktop > /dev/null 2>&1; done
"#;
    const GO: &str = "exec \"$@\"\n";

    /// The system asks for the password itself. Glyphs never sees it.
    fn as_root(command: &[&str]) -> Result<(), String> {
        let o = Command::new("pkexec").args(command).stdin(Stdio::null()).output();
        match o {
            Ok(o) if o.status.success() => Ok(()),
            // 127: nobody is there who could ask for it, as in some small desktops.
            Ok(o) if o.status.code() != Some(127) => Err(String::from_utf8_lossy(&o.stderr).trim().to_owned()),
            _ => Err(format!("{NO_WINDOW} Run this in a terminal instead: sudo {}", command.join(" "))),
        }
    }
    const NO_WINDOW: &str = "This desktop has no window that asks for the password.";

    /// Folders that only Glyphs uses, and nothing that a mistake could turn into the user's own.
    pub fn own(dir: &str) -> bool {
        re!(r"^(\/[^/]+){2,}\/Glyphs(\/(models|claude|updates))?$").is(dir) && !re!(r"\/\.\.?(\/|$)").is(dir)
    }

    fn away(path: &Path) -> Result<(), String> {
        let text = path.to_string_lossy();
        #[cfg(target_os = "macos")]
        let binned = super::super::pc::trash(path);
        #[cfg(not(target_os = "macos"))]
        let binned = run("gio", &["trash", &text]).is_ok();
        if binned || !path.exists() {
            return Ok(());
        }
        // Without a bin there is only this. It is our own program and nothing else.
        if path.is_dir() && !cfg!(target_os = "macos") { fs::remove_dir_all(path) } else { fs::remove_file(path) }.map_err(|e| e.to_string())
    }

    /// Closes this one. What waits for that goes on then, and nothing of this returns.
    fn close() -> Result<(), String> {
        shell::quit();
        std::thread::sleep(Duration::from_secs(40));
        Err("Glyphs did not close.".into())
    }

    fn fresh(dir: &Path) -> Result<(), String> {
        let _ = fs::remove_dir_all(dir);
        fs::create_dir_all(dir).map_err(|e| e.to_string())
    }

    impl Home {
        /// None for one that is only being tried out.
        pub fn find() -> Option<Home> {
            let exe = std::env::current_exe().ok()?;
            let word = fs::read_to_string(exe.with_file_name("package.txt")).ok();
            of(cfg!(target_os = "macos"), &exe, std::env::var_os("APPIMAGE").as_deref().map(Path::new), word.as_deref())
        }

        /// The names under which scripts/pack.mjs publishes them.
        pub fn file(&self) -> String {
            let chip = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
            match self.kind {
                Kind::Mac => format!("mac-{chip}"),
                k => format!("linux-{chip}-{}", format!("{k:?}").to_lowercase()),
            }
        }
        /// The system asks for a password, so it only happens when the user wants it. macOS asks for its permissions anew.
        pub fn by_hand(&self) -> bool {
            !matches!(self.kind, Kind::AppImage | Kind::Folder)
        }
        /// What starts with the computer.
        pub fn program(&self) -> &Path {
            &self.path
        }

        /// Replaces this app with the file that was downloaded. Its fingerprint has been checked by then.
        pub fn replace(&self, file: &Path, shown: bool, log: &Path) -> Result<(), String> {
            let (path, name, logged) = (self.path.to_string_lossy(), file.to_string_lossy(), log.to_string_lossy());
            let hidden: &[&str] = if shown { &[] } else { &[HIDDEN] };
            let wrong = |e: std::io::Error| e.to_string();
            if let Some((add, _)) = self.kind.listed() {
                as_root(&[add, &[&*name]].concat()).inspect_err(|e| {
                    if e.starts_with(NO_WINDOW) {
                        let _ = fs::write(log, e);
                    }
                })?;
                after(GO, &[&[&*path], hidden].concat())?;
                return close();
            }
            // Moving a file to another disk is copying it, so that happens first, and the swap itself is one step.
            let beside = |of: &Path| of.with_file_name(format!(".{}.new", of.file_name().unwrap_or_default().to_string_lossy()));
            match self.kind {
                Kind::Folder => {
                    let folder = self.path.parent().ok_or("It has no folder.")?;
                    let new = beside(folder);
                    fresh(&new)?;
                    run("tar", &["-xzf", &name, "-C", &new.to_string_lossy(), "--strip-components=1"])?;
                    if !new.join("glyphs").exists() {
                        return Err("That is not Glyphs.".into());
                    }
                    after(&format!("{SWAP}{GO}"), &[&[&*new.to_string_lossy(), &*folder.to_string_lossy(), &*logged, &*path], hidden].concat())?;
                }
                Kind::AppImage => {
                    let new = beside(&self.path);
                    fs::copy(file, &new).map_err(wrong)?;
                    fs::set_permissions(&new, fs::Permissions::from_mode(0o755)).map_err(wrong)?;
                    after(&format!("{SWAP}{GO}"), &[&[&*new.to_string_lossy(), &*path, &*logged, &*path], hidden].concat())?;
                }
                _ => {
                    let new = self.path.with_file_name(".Glyphs.new");
                    fresh(&new)?;
                    let app = unpacked(&name, &new).inspect_err(|_| _ = fs::remove_dir_all(&new))?;
                    let how: &[&str] = if shown { &[] } else { &["--args", HIDDEN] };
                    after(&format!("{SWAP}{ASK_ANEW}{GO}"), &[&[&*app.to_string_lossy(), &*path, &*logged, "/usr/bin/open", &*path], how].concat())?;
                }
            }
            close()
        }

        /// Takes Glyphs off this computer, and with it what can be fetched again, or also what the user has set.
        pub fn remove(&self, all: bool, data: &Data) -> Result<(), String> {
            match self.kind.listed() {
                Some((_, drop)) => as_root(drop)?,
                None if self.kind == Kind::Folder => away(self.path.parent().unwrap_or(&self.path))?,
                None => away(&self.path)?,
            }
            super::super::pc::start_with_system(super::super::pc::ENTRY, false, true);
            #[cfg(target_os = "linux")]
            if !self.by_hand() {
                super::super::pc::remove_from_menu();
            }
            // Settings and downloads share a folder here. Without the first, only what can be fetched again goes.
            let dirs: Vec<String> = if all { vec![data.settings.clone(), data.heavy.clone()] } else { ["models", "claude", "updates"].map(|d| data.heavy.join(d)).into() }.iter().map(|d| d.to_string_lossy().into_owned()).filter(|d| own(d)).collect();
            if !dirs.is_empty() {
                after("rm -rf \"$@\"\n", &dirs.iter().map(String::as_str).collect::<Vec<_>>())?;
            }
            shell::quit();
            Ok(())
        }
    }

    /// The app in a zip for macOS, if it is Glyphs and whole.
    fn unpacked(zip: &str, to: &Path) -> Result<PathBuf, String> {
        run("/usr/bin/ditto", &["-x", "-k", zip, &to.to_string_lossy()])?;
        let app = fs::read_dir(to).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "app")).ok_or("There is no app in it.")?;
        run("/usr/bin/codesign", &["--verify", "--deep", "--strict", &app.to_string_lossy()])?;
        let id = run("/usr/bin/plutil", &["-extract", "CFBundleIdentifier", "raw", "-o", "-", &app.join("Contents/Info.plist").to_string_lossy()])?;
        if id.trim() == "app.glyphs.desktop" { Ok(app) } else { Err("That is not Glyphs.".into()) }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn it_knows_what_it_is() {
            let linux = |exe: &str, image: Option<&str>, word: Option<&str>| of(false, Path::new(exe), image.map(Path::new), word).map(|h| (h.kind, h.path.to_string_lossy().into_owned()));
            assert_eq!(linux("/tmp/.mount_x/Glyphs", Some("/home/a/Glyphs.AppImage"), Some("deb")), Some((Kind::AppImage, "/home/a/Glyphs.AppImage".into())));
            assert_eq!(linux("/home/a/.local/opt/Glyphs/Glyphs", None, Some("folder\n")), Some((Kind::Folder, "/home/a/.local/opt/Glyphs/glyphs".into())));
            assert_eq!(linux("/opt/Glyphs/Glyphs", None, Some("rpm")), Some((Kind::Rpm, "/usr/bin/glyphs".into())));
            assert_eq!(linux("/opt/Glyphs/Glyphs", None, None).unwrap().0, Kind::Deb);
            assert!(linux("/home/a/Glyphs", None, Some("deb")).is_none() && linux("/home/a/Glyphs", None, None).is_none());
            let mac = |exe: &str| of(true, Path::new(exe), None, None).map(|h| h.path.to_string_lossy().into_owned());
            assert_eq!(mac("/Applications/Glyphs.app/Contents/MacOS/Glyphs").as_deref(), Some("/Applications/Glyphs.app"));
            assert!(mac("/Volumes/Glyphs/Glyphs.app/Contents/MacOS/Glyphs").is_none() && mac("/usr/bin/x").is_none());
        }

        #[test]
        fn only_folders_of_our_own_are_deleted() {
            for ok in ["/home/a/.config/Glyphs", "/home/a/.config/Glyphs/models"] {
                assert!(own(ok), "{ok}");
            }
            for no in ["/Glyphs", "/home/Glyphs/x", "/home/a", "/home/a/../Glyphs", "/home/a/.config/Glyphs/", "/home/a/Glyphs/notes", ""] {
                assert!(!own(no), "{no}");
            }
        }

        #[test]
        fn a_new_one_takes_the_place_of_the_old_one() {
            let d = std::env::temp_dir().join(format!("glyphs-swap-{}", std::process::id()));
            fresh(&d).unwrap();
            let at = |n: &str| d.join(n).to_string_lossy().into_owned();
            let swap = |new: &str| Command::new("/bin/sh").args(["-c", &format!("{SWAP}{GO}"), "x", &at(new), &at("old"), &at("log"), "true"]).status().unwrap();
            fs::write(at("old"), "1").unwrap();
            fs::write(at("new"), "2").unwrap();
            assert!(swap("new").success());
            assert_eq!(fs::read_to_string(at("old")).unwrap(), "2");
            // When it is not there, the old one stays, and the log says why.
            assert!(swap("nothing").success());
            assert_eq!((fs::read_to_string(at("old")).unwrap().as_str(), Path::new(&at("log")).exists()), ("2", true));
            fs::remove_dir_all(&d).unwrap();
        }
    }
}
pub use here::Home;

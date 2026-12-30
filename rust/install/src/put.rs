//! Puts Glyphs in its place: the system does that for a package, and a folder goes to the user's own programs.
use crate::{
    get::{Package, Source},
    system::{Kind, System, has, me},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

pub enum Step {
    Getting { done: u64, total: u64 },
    Putting,
}

/// Runs as the system's own user. Before anything is installed, the file is copied to where nobody else can change it,
/// and checked once more. What it needs comes as arguments, so nothing has to be quoted.
const AS_ROOT: &str = r#"
set -e
umask 022
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; chmod 755 "$d"
cp -- "$1" "$d/$2"; cd "$d"
printf '%s  %s\n' "$3" "$2" | sha256sum -c - > /dev/null
export DEBIAN_FRONTEND=noninteractive
case $4 in
  deb) apt-get -o DPkg::Lock::Timeout=120 install -y "./$2" || { apt-get update; apt-get -o DPkg::Lock::Timeout=120 install -y "./$2"; } ;;
  rpm) dnf install -y "./$2" ;;
  zypper) zypper --non-interactive install --allow-unsigned-rpm "./$2" ;;
  pacman) pacman -U --noconfirm "./$2" ;;
esac
"#;

/// The last things a program said, which is where it says what went wrong.
fn said(o: &Output) -> String {
    let all = format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let mut lines: Vec<&str> = all.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if let Some(first) = lines.iter().position(|l| l.starts_with("E: ") || l.to_lowercase().starts_with("error")) {
        lines.drain(..first);
    }
    let from = lines.len().saturating_sub(3);
    lines[from..].join(" ").chars().take(220).collect()
}

fn as_root(kind: &str, file: &Path, p: &Package, terminal: bool) -> Result<(), String> {
    let file = file.to_str().ok_or("The name of your home folder cannot be used here.")?;
    let args = ["/bin/sh", "-c", AS_ROOT, "glyphs", file, &p.name, &p.sha256, kind];
    let run = |program: &str, args: &[&str]| Command::new(program).args(args).output().map_err(|e| format!("{program}: {e}"));
    let out = if me() == 0 {
        run(args[0], &args[1..])?
    } else if terminal && has("sudo") {
        // It asks in the terminal, which it opens by itself.
        run("sudo", &args)?
    } else {
        if !has("pkexec") {
            return Err(NO_WINDOW.into());
        }
        let out = run("pkexec", &args)?;
        match out.status.code() {
            Some(126) => return Err("Your system needs your password once to install Glyphs. Nothing was changed.".into()),
            Some(127) => return Err(NO_WINDOW.into()),
            _ => out,
        }
    };
    if out.status.success() { Ok(()) } else { Err(format!("Your system said: {}", said(&out))) }
}
const NO_WINDOW: &str = "This desktop has no window that asks for your password. Open a terminal here and run: sh Glyphs-linux.run --text";

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute()).ok_or_else(|| "Your home folder could not be found.".into())
}

/// Unpacks it beside the old one and then swaps them, so that there is always a whole one.
fn folder(file: &Path, above: &Path) -> Result<PathBuf, String> {
    let bad = |e: std::io::Error| format!("Glyphs could not be put into {}: {e}", above.display());
    let (place, fresh, old) = (above.join("Glyphs"), above.join(".Glyphs.new"), above.join(".Glyphs.before"));
    for d in [&fresh, &old] {
        if d.exists() {
            fs::remove_dir_all(d).map_err(bad)?;
        }
    }
    fs::create_dir_all(&fresh).map_err(bad)?;
    let out = Command::new("tar").arg("-xzf").arg(file).arg("-C").arg(&fresh).arg("--strip-components=1").output().map_err(bad)?;
    if !out.status.success() || !fresh.join("glyphs").exists() {
        fs::remove_dir_all(&fresh).ok();
        return Err(format!("Glyphs could not be unpacked. {}", said(&out)));
    }
    if place.exists() {
        fs::rename(&place, &old).map_err(bad)?;
    }
    if let Err(e) = fs::rename(&fresh, &place) {
        fs::rename(&old, &place).ok();
        return Err(bad(e));
    }
    fs::remove_dir_all(&old).ok();
    Ok(place.join("glyphs"))
}

/// Libraries that only the system can bring.
fn missing(program: &Path) -> Vec<String> {
    let out = Command::new("ldd").arg(program).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).lines().filter(|l| l.contains("not found")).filter_map(|l| l.split_whitespace().next()).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// Everything from the download to the end. Returns what starts Glyphs. `tell` says whether to go on.
pub fn install(system: &System, from: &Source, terminal: bool, tell: &mut dyn FnMut(Step) -> bool) -> Result<PathBuf, String> {
    if system.kind == Kind::Folder && me() == 0 {
        return Err("On this Linux, Glyphs belongs to one user. Please start this again without sudo.".into());
    }
    let p = from.find(&system.key())?;
    let dir = if me() == 0 { std::env::temp_dir() } else { home()?.join(".cache") }.join(format!("glyphs-install-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| format!("The download could not be saved: {e}"))?;
    let done = (|| {
        let file = from.get(&p, &dir, &mut |done| tell(Step::Getting { done, total: p.size }))?;
        if !tell(Step::Putting) {
            return Err("It was given up.".into());
        }
        let kind = match system.kind {
            Kind::Deb => "deb",
            Kind::Rpm => "rpm",
            Kind::Zypper => "zypper",
            Kind::Pacman => "pacman",
            Kind::Folder => {
                let program = folder(&file, &home()?.join(".local/opt"))?;
                let lacks = missing(&program.with_file_name("Glyphs"));
                if !lacks.is_empty() {
                    return Err(format!("Glyphs is in place, but your system lacks {}. Install that with your system's own tool, then open {}.", lacks.join(", "), program.display()));
                }
                return Ok(program);
            }
        };
        as_root(kind, &file, &p, terminal)?;
        let program = PathBuf::from("/usr/bin/glyphs");
        if program.exists() { Ok(program) } else { Err("Your system says it is done, but Glyphs is not there.".into()) }
    })();
    fs::remove_dir_all(&dir).ok();
    done
}

/// Starts it so that it stays when this one ends.
pub fn open(program: &Path) {
    use std::os::unix::process::CommandExt;
    Command::new(program).process_group(0).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_swapped_whole() {
        let dir = std::env::temp_dir().join(format!("glyphs-put-{}", std::process::id()));
        fs::create_dir_all(dir.join("Glyphs")).unwrap();
        let pack = |text: &str| {
            fs::write(dir.join("Glyphs/glyphs"), text).unwrap();
            assert!(Command::new("tar").current_dir(&dir).args(["-czf", "it.tar.gz", "Glyphs"]).status().unwrap().success());
            dir.join("it.tar.gz")
        };
        let above = dir.join("opt");
        for text in ["one", "two"] {
            assert_eq!(fs::read_to_string(folder(&pack(text), &above).unwrap()).unwrap(), text);
        }
        fs::write(dir.join("it.tar.gz"), "not one").unwrap();
        assert!(folder(&dir.join("it.tar.gz"), &above).is_err());
        assert_eq!(fs::read_to_string(above.join("Glyphs/glyphs")).unwrap(), "two");
        assert_eq!(fs::read_dir(&above).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
}

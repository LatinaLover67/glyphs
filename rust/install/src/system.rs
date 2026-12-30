//! Which Linux this is, and what installs programs on it.
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Deb,
    Rpm,
    Zypper,
    Pacman,
    /// For every other Linux, and for those that do not let anybody change them: a folder of the user's own.
    Folder,
}

#[derive(Clone, Debug)]
pub struct System {
    pub name: String,
    pub arch: &'static str,
    pub kind: Kind,
}

fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('=')).map(|v| v.trim_matches(['"', '\'']))
}

/// A program that is there for everybody.
pub fn has(program: &str) -> bool {
    ["/usr/bin", "/bin", "/usr/sbin", "/sbin", "/run/current-system/sw/bin"].iter().any(|d| Path::new(d).join(program).exists())
}

fn choose(ids: &[&str], arch: &str, locked: bool, has: impl Fn(&str) -> bool) -> Kind {
    let is = |names: &[&str]| ids.iter().any(|i| names.contains(i));
    if locked {
        Kind::Folder
    } else if is(&["debian", "ubuntu"]) && has("apt-get") {
        Kind::Deb
    } else if is(&["fedora", "rhel", "centos"]) && has("dnf") {
        Kind::Rpm
    } else if ids.iter().any(|i| i.contains("suse")) && has("zypper") {
        Kind::Zypper
    } else if is(&["arch"]) && has("pacman") && arch == "x64" {
        Kind::Pacman
    } else {
        Kind::Folder
    }
}

impl System {
    pub fn find() -> Self {
        let text = std::fs::read_to_string("/etc/os-release").or_else(|_| std::fs::read_to_string("/usr/lib/os-release")).unwrap_or_default();
        // Fedora Silverblue and its relatives, openSUSE Aeon, and the Steam Deck keep the system as it was delivered.
        let locked = Path::new("/run/ostree-booted").exists() || has("transactional-update") || value(&text, "ID") == Some("steamos");
        Self::read(&text, std::env::consts::ARCH, locked, has)
    }

    fn read(text: &str, arch: &str, locked: bool, has: impl Fn(&str) -> bool) -> Self {
        let arch = if arch == "aarch64" { "arm64" } else { "x64" };
        let name = value(text, "PRETTY_NAME").or(value(text, "NAME")).unwrap_or("Linux");
        let name = name.split(" (").next().unwrap_or(name).replace("GNU/Linux ", "").replace(" GNU/Linux", "");
        let ids: Vec<&str> = [value(text, "ID"), value(text, "ID_LIKE")].into_iter().flatten().flat_map(str::split_whitespace).collect();
        Self { name: if name.is_empty() { "Linux".into() } else { name.chars().take(40).collect() }, arch, kind: choose(&ids, arch, locked, has) }
    }

    /// Its name in latest.json, see fileKey in src/services/update/unix.ts.
    pub fn key(&self) -> String {
        let kind = match self.kind {
            Kind::Deb => "deb",
            Kind::Rpm | Kind::Zypper => "rpm",
            Kind::Pacman => "pacman",
            Kind::Folder => "folder",
        };
        format!("linux-{}-{kind}", self.arch)
    }
}

/// Who runs this. 0 is the system's own user.
pub fn me() -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").map_or(1, |m| m.uid())
}

/// Whether this desktop is dark.
pub fn dark() -> bool {
    let said = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "color-scheme"]).output();
    if said.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("dark")) {
        return true;
    }
    let config = std::env::var_os("HOME").map(|h| Path::new(&h).join(".config/kdeglobals"));
    config.and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| value(&t, "ColorScheme").map(|v| v.contains("Dark"))).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_linux_gets_what_fits_it() {
        let all = |_: &str| true;
        let find = |text: &str, arch: &str, locked: bool| {
            let s = System::read(text, arch, locked, all);
            (s.key(), s.name)
        };
        for (text, arch, locked, key, name) in [
            ("PRETTY_NAME=\"Ubuntu 24.04.3 LTS\"\nNAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\n", "x86_64", false, "linux-x64-deb", "Ubuntu 24.04.3 LTS"),
            ("PRETTY_NAME=\"Debian GNU/Linux 13 (trixie)\"\nID=debian\n", "aarch64", false, "linux-arm64-deb", "Debian 13"),
            ("NAME=\"Linux Mint\"\nPRETTY_NAME=\"Linux Mint 22\"\nID=linuxmint\nID_LIKE=\"ubuntu debian\"\n", "x86_64", false, "linux-x64-deb", "Linux Mint 22"),
            ("PRETTY_NAME=\"Fedora Linux 43 (Workstation Edition)\"\nID=fedora\n", "aarch64", false, "linux-arm64-rpm", "Fedora Linux 43"),
            ("PRETTY_NAME=\"Fedora Linux 43 (Silverblue)\"\nID=fedora\n", "x86_64", true, "linux-x64-folder", "Fedora Linux 43"),
            ("PRETTY_NAME=\"openSUSE Tumbleweed\"\nID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n", "x86_64", false, "linux-x64-rpm", "openSUSE Tumbleweed"),
            ("PRETTY_NAME=\"Manjaro Linux\"\nID=manjaro\nID_LIKE=arch\n", "x86_64", false, "linux-x64-pacman", "Manjaro Linux"),
            ("PRETTY_NAME=\"Arch Linux ARM\"\nID=archarm\nID_LIKE=arch\n", "aarch64", false, "linux-arm64-folder", "Arch Linux ARM"),
            ("PRETTY_NAME=\"Void Linux\"\nID=\"void\"\n", "x86_64", false, "linux-x64-folder", "Void Linux"),
            ("", "x86_64", false, "linux-x64-folder", "Linux"),
        ] {
            assert_eq!(find(text, arch, locked), (key.to_owned(), name.to_owned()));
        }
        // Many have the tools of another family installed as well, and those must not be used.
        assert_eq!(System::read("ID=arch\n", "x86_64", false, |p| p == "apt-get").kind, Kind::Folder);
    }
}

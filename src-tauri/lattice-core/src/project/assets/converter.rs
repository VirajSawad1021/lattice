//! The program that turns an SVG or WebP figure into a file LaTeX can
//! include, and what to say when none here can. A writer is told the tool
//! and the command that installs it on this system, never that a tool is
//! missing when it is installed under a name Lattice did not look for:
//! ImageMagick 6, which Debian 12 and Ubuntu 22.04 and 24.04 ship, is
//! `convert`, not ImageMagick 7's `magick`.

use crate::commands;
use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Converter {
    /// librsvg's: an SVG stays vector in the PDF it writes.
    RsvgConvert,
    Magick,
    /// ImageMagick 6.
    Convert,
    /// macOS's own image tool, for WebP.
    Sips,
}

impl Converter {
    /// The first converter here for an SVG (to PDF) or a WebP (to PNG),
    /// given which programs are `installed`.
    pub(super) fn find(svg: bool, installed: impl Fn(&str) -> bool) -> Option<Self> {
        let order: &[Self] = if svg {
            &[Self::RsvgConvert, Self::Magick, Self::Convert]
        } else {
            &[Self::Magick, Self::Convert, Self::Sips]
        };
        order
            .iter()
            .copied()
            .find(|converter| converter.runs_here() && installed(converter.program()))
    }

    fn program(self) -> &'static str {
        match self {
            Self::RsvgConvert => "rsvg-convert",
            Self::Magick => "magick",
            Self::Convert => "convert",
            Self::Sips => "sips",
        }
    }

    /// `convert` on Windows is the system's FAT-to-NTFS volume converter,
    /// in System32, which is on the search path.
    fn runs_here(self) -> bool {
        match self {
            Self::Convert => !cfg!(windows),
            Self::Sips => cfg!(target_os = "macos"),
            Self::RsvgConvert | Self::Magick => true,
        }
    }

    pub(super) fn command(self, source: &Path, destination: &Path) -> Command {
        let mut command = commands::command(self.program());
        match self {
            Self::RsvgConvert => command.args(["-f", "pdf", "-o"]).arg(destination).arg(source),
            Self::Magick | Self::Convert => command.arg(source).arg(destination),
            Self::Sips => {
                command.args(["-s", "format", "png"]).arg(source).arg("--out").arg(destination)
            }
        };
        command
    }
}

/// Runs a converter that writes `destination`: `None` once it wrote it, else
/// what it printed to stderr. A run that fails part way can leave an empty or
/// partial file there (ImageMagick 7 creates the PDF before its security
/// policy refuses to write it), which `convert_figure`'s up-to-date check
/// would take as converted on the next insertion. So whatever the run changed
/// there goes, and an earlier conversion it never touched stays.
pub(super) fn run(mut command: Command, destination: &Path) -> io::Result<Option<String>> {
    let stamp =
        |path: &Path| fs::metadata(path).ok().map(|value| (value.len(), value.modified().ok()));
    let before = stamp(destination);
    let output = command.output()?;
    if output.status.success() && destination.is_file() {
        return Ok(None);
    }
    if stamp(destination) != before {
        let _ = fs::remove_file(destination);
    }
    Ok(Some(String::from_utf8_lossy(&output.stderr).trim().to_string()))
}

/// What to say when no converter for the figure is here.
pub(super) fn missing(svg: bool) -> String {
    let (kind, tool) = if svg { ("SVG", svg_tool()) } else { ("WebP", Tool::ImageMagick) };
    let command = install_command(tool);
    let tool = tool.name();
    match command {
        Some(command) => format!("{kind} insertion needs {tool}: install it with “{command}”. The figure can still be previewed in Lattice."),
        None => format!("{kind} insertion needs {tool}: install it with your system's package manager. The figure can still be previewed in Lattice."),
    }
}

/// What to say when ImageMagick's security policy refused an SVG, which
/// Debian's and Ubuntu's ImageMagick 6 policy does for any PDF; `None` for
/// any other failure, or where Lattice knows no command for rsvg-convert.
pub(super) fn refused(converter: Converter, svg: bool, stderr: &str) -> Option<String> {
    if !(svg && matches!(converter, Converter::Magick | Converter::Convert)) {
        return None;
    }
    if !refused_by_policy(stderr) {
        return None;
    }
    let command = install_command(Tool::RsvgConvert)?;
    Some(format!("ImageMagick's security policy here does not let it convert SVG to PDF, so SVG insertion needs rsvg-convert: install it with “{command}”. The figure can still be previewed in Lattice."))
}

/// ImageMagick's words for a refusal under its security policy: "not allowed
/// by the security policy" from 6.9.10, "not authorized by the security
/// policy" in 7.1, and "not authorized `out.pdf'" in 6.9.7 (Ubuntu 18.04).
fn refused_by_policy(stderr: &str) -> bool {
    let stderr = stderr.to_ascii_lowercase();
    stderr.contains("security policy") || stderr.contains("not authorized")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    RsvgConvert,
    ImageMagick,
}

impl Tool {
    fn name(self) -> &'static str {
        match self {
            Self::RsvgConvert => "rsvg-convert",
            Self::ImageMagick => "ImageMagick",
        }
    }
}

/// The tool an SVG needs here: rsvg-convert, except on Windows, where
/// ImageMagick has an installer and rsvg-convert has none of its own.
fn svg_tool() -> Tool {
    if cfg!(windows) {
        Tool::ImageMagick
    } else {
        Tool::RsvgConvert
    }
}

/// The command that installs `tool` here: Homebrew's on macOS, winget's on
/// Windows, and on Linux the distribution's own package manager.
fn install_command(tool: Tool) -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some(match tool {
            Tool::RsvgConvert => "brew install librsvg",
            Tool::ImageMagick => "brew install imagemagick",
        })
    } else if cfg!(windows) {
        (tool == Tool::ImageMagick).then_some("winget install ImageMagick.ImageMagick")
    } else {
        linux_install_command(&crate::os_release::read()?, tool)
    }
}

/// The command for `tool` on the distribution an os-release(5) describes, by
/// its `ID`, else the distributions `ID_LIKE` names (Linux Mint's is
/// `ubuntu debian`, openSUSE Tumbleweed's `opensuse suse`).
fn linux_install_command(os_release: &str, tool: Tool) -> Option<&'static str> {
    let field = |key: &str| crate::os_release::field(os_release, key).unwrap_or_default();
    let (id, like) = (field("ID"), field("ID_LIKE"));
    id.split_whitespace().chain(like.split_whitespace()).find_map(|name| {
        Some(match (name, tool) {
            ("debian" | "ubuntu", Tool::RsvgConvert) => "sudo apt install librsvg2-bin",
            ("debian" | "ubuntu", Tool::ImageMagick) => "sudo apt install imagemagick",
            ("fedora" | "rhel" | "centos", Tool::RsvgConvert) => "sudo dnf install librsvg2-tools",
            ("fedora" | "rhel" | "centos", Tool::ImageMagick) => "sudo dnf install ImageMagick",
            ("arch", Tool::RsvgConvert) => "sudo pacman -S librsvg",
            ("arch", Tool::ImageMagick) => "sudo pacman -S imagemagick",
            ("opensuse" | "suse", Tool::RsvgConvert) => "sudo zypper install rsvg-convert",
            ("opensuse" | "suse", Tool::ImageMagick) => "sudo zypper install ImageMagick",
            _ => return None,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // The bug: on Linux with the distribution's ImageMagick 6 as the only SVG
    // tool, inserting an SVG said rsvg-convert or ImageMagick was needed.
    #[cfg(not(windows))]
    #[test]
    fn an_svg_is_converted_with_imagemagick_6_when_it_is_the_only_tool() {
        assert_eq!(Converter::find(true, |program| program == "convert"), Some(Converter::Convert));
        assert_eq!(
            Converter::find(false, |program| program == "convert"),
            Some(Converter::Convert)
        );
        let everything = |_: &str| true;
        assert_eq!(Converter::find(true, everything), Some(Converter::RsvgConvert));
        assert_eq!(
            Converter::find(true, |program| program != "rsvg-convert"),
            Some(Converter::Magick)
        );
        assert_eq!(Converter::find(true, |_| false), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_never_runs_its_volume_converter_as_imagemagick() {
        assert_eq!(Converter::find(true, |program| program == "convert"), None);
    }

    #[test]
    fn a_security_policy_refusal_is_told_from_a_drawing_imagemagick_cannot_read() {
        // ImageMagick 6.9.11 as Debian 12's source words it, 7.1.2 run with a
        // policy.xml that refuses PDF, and 6.9.7 as Debian 9's source words it.
        for refusal in [
            "convert-im6.q16: attempt to perform an operation not allowed by the security policy `PDF' @ error/constitute.c/IsCoderAuthorized/426.",
            "magick: attempt to perform an operation not authorized by the security policy `PDF' @ error/constitute.c/IsCoderAuthorized/456.",
            "convert-im6.q16: not authorized `figures/diagram-converted.pdf' @ error/constitute.c/WriteImage/1037.",
        ] {
            assert!(refused_by_policy(refusal), "{refusal}");
        }
        // A truncated SVG, as ImageMagick 7.1.2 and rsvg-convert 2.63 say it.
        for failure in [
            "magick: attributes construct error\n `No such file or directory` @ error/svg.c/SVGError/3103.",
            "Error reading SVG broken.svg: XML parse error: Error domain 1 code 73 on line 1 column 51 of data: Couldn't find end of Start Tag svg line 1",
        ] {
            assert!(!refused_by_policy(failure), "{failure}");
        }
        assert_eq!(refused(Converter::RsvgConvert, true, "not authorized"), None);
        assert_eq!(
            refused(Converter::Convert, false, "not allowed by the security policy `PNG'"),
            None
        );
    }

    #[test]
    fn names_the_package_each_distribution_installs_rsvg_convert_from() {
        // Each distribution's own /etc/os-release, cut to its ID lines.
        let ubuntu = "NAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nID=ubuntu\nID_LIKE=debian\n";
        let debian =
            "PRETTY_NAME=\"Debian GNU/Linux 12 (bookworm)\"\nVERSION_ID=\"12\"\nID=debian\n";
        let mint = "NAME=\"Linux Mint\"\nID=linuxmint\nID_LIKE=\"ubuntu debian\"\n";
        let fedora = "NAME=\"Fedora Linux\"\nID=fedora\nVERSION_ID=41\n";
        let rocky = "NAME=\"Rocky Linux\"\nID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"\n";
        let arch = "NAME=\"Arch Linux\"\nID=arch\n";
        let manjaro = "NAME=\"Manjaro Linux\"\nID=manjaro\nID_LIKE=arch\n";
        let tumbleweed =
            "NAME=\"openSUSE Tumbleweed\"\nID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n";
        let alpine = "NAME=\"Alpine Linux\"\nID=alpine\nVERSION_ID=3.20.3\n";
        for (os_release, command) in [
            (ubuntu, Some("sudo apt install librsvg2-bin")),
            (debian, Some("sudo apt install librsvg2-bin")),
            (mint, Some("sudo apt install librsvg2-bin")),
            (fedora, Some("sudo dnf install librsvg2-tools")),
            (rocky, Some("sudo dnf install librsvg2-tools")),
            (arch, Some("sudo pacman -S librsvg")),
            (manjaro, Some("sudo pacman -S librsvg")),
            (tumbleweed, Some("sudo zypper install rsvg-convert")),
            (alpine, None),
        ] {
            assert_eq!(
                linux_install_command(os_release, Tool::RsvgConvert),
                command,
                "{os_release}"
            );
        }
        assert_eq!(
            linux_install_command(fedora, Tool::ImageMagick),
            Some("sudo dnf install ImageMagick")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_conversion_leaves_nothing_a_later_insertion_would_take_as_converted() {
        let fixture = crate::project::test_support::Fixture::project("figure-converter-run");
        let destination = fixture.path("figures/diagram-converted.pdf");
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        let shell = |script: &str| {
            let mut command = Command::new("sh");
            command.args(["-c", script]).arg(&destination);
            command
        };

        // ImageMagick 7 creates the PDF, empty, before its policy refuses it.
        let refusal = shell(": > \"$0\"; echo 'magick: attempt to perform an operation not authorized by the security policy' >&2; exit 1");
        assert_eq!(
            run(refusal, &destination).unwrap().as_deref(),
            Some("magick: attempt to perform an operation not authorized by the security policy")
        );
        assert!(!destination.exists());

        // An earlier conversion a failed run never touched stays.
        fs::write(&destination, "%PDF-1.4 an earlier conversion").unwrap();
        assert_eq!(run(shell("exit 1"), &destination).unwrap().as_deref(), Some(""));
        assert_eq!(fs::read_to_string(&destination).unwrap(), "%PDF-1.4 an earlier conversion");

        let converted = shell("printf '%%PDF-1.4 new' > \"$0\"");
        assert_eq!(run(converted, &destination).unwrap(), None);
        assert_eq!(fs::read_to_string(&destination).unwrap(), "%PDF-1.4 new");
    }
}

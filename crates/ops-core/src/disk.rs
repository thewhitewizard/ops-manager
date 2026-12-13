//! Disk space of a remote host, read from `df`.

use serde::Serialize;

use crate::{Error, Result, connection::Output};

/// The POSIX format: one line per file system, sizes in KiB.
pub(crate) const LIST: &str = "df -kP";
const KIB: u64 = 1024;

/// Not disks: memory, kernel interfaces, and views of another file system.
/// Docker mounts one `overlay` per container, each reporting the whole disk.
const VIRTUAL: &[&str] = &[
    "cgroup",
    "cgroup2",
    "devfs",
    "devtmpfs",
    "efivarfs",
    "fuse-overlayfs",
    "none",
    "overlay",
    "overlayfs",
    "ramfs",
    "shm",
    "squashfs",
    "tmpfs",
    "udev",
];
/// Read-only images, always full, such as snaps.
const IMAGE_DEVICE: &str = "/dev/loop";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Disk {
    pub device: String,
    /// Where it is mounted; the shortest path if there are several.
    pub mount: String,
    /// All sizes are in bytes.
    pub size: u64,
    pub used: u64,
    /// Less than `size - used` when a part is reserved to the administrator.
    pub available: u64,
}

pub(crate) fn read(output: &Output) -> Result<Vec<Disk>> {
    let disks = parse(&output.stdout);
    // `df` also fails when a single mount cannot be read: use what it gave.
    if disks.is_empty() {
        let reason = match (output.stderr.trim(), output.status) {
            ("", Some(0)) => "df lists no disk on this host".to_owned(),
            ("", Some(code)) => format!("df ended with code {code}"),
            ("", None) => "df did not answer".to_owned(),
            (stderr, _) => stderr.to_owned(),
        };
        return Err(Error::Disk(reason));
    }
    Ok(disks)
}

fn parse(stdout: &str) -> Vec<Disk> {
    let mut disks: Vec<Disk> = Vec::new();
    for disk in stdout.lines().filter_map(parse_line) {
        if VIRTUAL.contains(&disk.device.as_str())
            || disk.device.starts_with(IMAGE_DEVICE)
            || disk.size == 0
        {
            continue;
        }
        match disks.iter_mut().find(|known| known.device == disk.device) {
            Some(known) if disk.mount.len() < known.mount.len() => *known = disk,
            Some(_) => {}
            None => disks.push(disk),
        }
    }
    disks.sort_by(|a, b| a.mount.cmp(&b.mount));
    disks
}

/// Reads `device size used available capacity% mount`. The header, whatever
/// its language, has no numbers and is skipped.
fn parse_line(line: &str) -> Option<Disk> {
    let mut rest = line;
    let mut field = || {
        let text = rest.trim_start();
        let (field, after) = text.split_once(char::is_whitespace)?;
        rest = after;
        Some(field)
    };
    let device = field()?.to_owned();
    let mut bytes = || field()?.parse::<u64>().ok()?.checked_mul(KIB);
    let (size, used, available) = (bytes()?, bytes()?, bytes()?);
    field()?;
    Some(Disk {
        device,
        mount: rest.trim().to_owned(),
        size,
        used,
        available,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_real_disks_once() {
        let disks = parse(
            "Sys. de fichiers blocs de 1024 Utilisé Disponible Capacité Monté sur\n\
             tmpfs          1228800   3584  1225216   1% /run\n\
             /dev/sda1    100663296 18874368 81788928  18% /\n\
             /dev/sda13     1012736 132096   813056  14% /boot\n\
             /dev/loop3       65536  65536        0 100% /snap/core/1\n\
             overlay      100663296 18874368 81788928  18% /var/lib/docker/rootfs/overlayfs/f4\n\
             /dev/sda1    100663296 18874368 81788928  18% /srv/a bind\n\
             //nas/media     204800 102400   102400  50% /mnt/My Media\n\
             systemd-1            0      0        0    - /proc/sys/fs/binfmt_misc\n",
        );
        let mounts: Vec<_> = disks.iter().map(|disk| disk.mount.as_str()).collect();
        assert_eq!(mounts, ["/", "/boot", "/mnt/My Media"]);
        assert_eq!(disks[0].size, 96 * 1024 * 1024 * 1024);
        assert_eq!(disks[0].used, 18 * 1024 * 1024 * 1024);
    }

    #[test]
    fn a_partial_failure_still_gives_the_other_disks() {
        let output = |stdout: &str| Output {
            status: Some(1),
            stdout: stdout.into(),
            stderr: "df: /mnt: Permission denied\n".into(),
        };
        assert_eq!(read(&output("/dev/sda1 10 5 5 50% /\n")).unwrap().len(), 1);
        let error = read(&output("tmpfs 10 5 5 50% /run\n")).unwrap_err();
        assert!(error.to_string().contains("/mnt: Permission denied"));
    }
}

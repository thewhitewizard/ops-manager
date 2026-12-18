//! The disks of a demo host.

use crate::docker::Reply;

/// What a small server with a few containers answers.
const TABLE: &str = "\
Filesystem     1024-blocks     Used Available Capacity Mounted on
tmpfs              1228800     3584   1225216       1% /run
/dev/sda1        100663296 41943040  54525952      44% /
tmpfs              6081740        0   6081740       0% /dev/shm
/dev/sda13         1012736   132096    813056      14% /boot
/dev/sda15          107520     6246    101274       6% /boot/efi
/dev/sdb1        515928320 448790528 40857600      92% /srv/backup
overlay          100663296 41943040  54525952      44% /var/lib/docker/rootfs/overlayfs/f4ab
overlay          100663296 41943040  54525952      44% /var/lib/docker/rootfs/overlayfs/0341
tmpfs              1228800       12   1228788       1% /run/user/1000
";

/// Of the main disk, in the table.
const USED: u64 = 41_943_040;
const AVAILABLE: u64 = 54_525_952;

/// `freed` is what was deleted on the main disk, in bytes.
pub fn answer(command: &str, freed: u64) -> Option<Reply> {
    let freed = freed / 1024;
    (command == "df -kP").then(|| Reply::Text {
        text: TABLE
            .replace(&USED.to_string(), &(USED - freed).to_string())
            .replace(&AVAILABLE.to_string(), &(AVAILABLE + freed).to_string()),
        status: 0,
    })
}

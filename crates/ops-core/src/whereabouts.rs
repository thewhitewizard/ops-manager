//! Finds the folder a shell is in, without its help.
//!
//! The terminals of a connection are the children of its `sshd` process that
//! have a tty. Linux tells where each of them is. Terminals open one at a time,
//! so both sides sorted by age match, as long as there are as many.

use crate::tmux::WindowRef;

/// Prints the age, the process and the folder of each terminal. When something
/// runs in a shell, such as another shell, its folder is the one that counts;
/// it cannot be read when it belongs to someone else.
///
/// `exec` keeps `sshd` as the parent, and lets any login shell run it: there is
/// no quote nor backslash inside.
pub(crate) const LIST: &str = "exec sh -c 'for d in /proc/[0-9]*; do \
    { read -r s < $d/stat; } 2>/dev/null || continue; \
    set -- ${s##*) }; \
    if [ \"$2\" = \"$PPID\" ] && [ \"$5\" != 0 ]; then \
    f=$(readlink /proc/$6/cwd 2>/dev/null) || f=$(readlink $d/cwd 2>/dev/null) || f=; \
    echo \"${20} ${d#/proc/} $f\"; \
    fi; done'";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Terminal {
    /// When it started, in ticks.
    started: u64,
    pub process: u32,
    /// Empty when it cannot be read.
    pub folder: String,
}

/// The oldest first.
pub(crate) fn parse(stdout: &str) -> Vec<Terminal> {
    let mut terminals: Vec<_> = stdout.lines().filter_map(parse_line).collect();
    terminals.sort();
    terminals
}

fn parse_line(line: &str) -> Option<Terminal> {
    let mut fields = line.splitn(3, ' ');
    Some(Terminal {
        started: fields.next()?.parse().ok()?,
        process: fields.next()?.parse().ok()?,
        folder: fields
            .next()
            .filter(|folder| folder.starts_with('/'))
            .map(|folder| folder.trim_end_matches(" (deleted)").to_owned())
            .unwrap_or_default(),
    })
}

/// The process in the foreground of a terminal, from the `stat` of its shell.
pub(crate) fn foreground(stat: &str) -> Option<u32> {
    let (_, fields) = stat.rsplit_once(") ")?;
    let process = fields.split(' ').nth(5)?.parse().ok()?;
    (process > 0).then_some(process)
}

/// Tells which process is behind each shell. `known` are the shells still open,
/// the oldest first, with their process once it was found. Nothing is guessed
/// when the numbers differ, as while a shell closes.
pub(crate) fn identify(known: &mut [Option<u32>], terminals: &[Terminal]) {
    let mut free = terminals.iter().map(|terminal| terminal.process);
    let free: Vec<_> = free
        .by_ref()
        .filter(|process| !known.contains(&Some(*process)))
        .collect();
    let unknown: Vec<_> = known.iter_mut().filter(|known| known.is_none()).collect();
    if unknown.len() == free.len() {
        for (shell, process) in unknown.into_iter().zip(free) {
            *shell = Some(process);
        }
    }
}

pub(crate) fn of_window(at: WindowRef) -> String {
    format!(
        "tmux -u display-message -p -t @{} '#{{pane_current_path}}'",
        at.window
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_terminals_from_the_oldest() {
        let terminals = parse("Welcome!\n900 41 /srv/my app\n120 77 \n130 12 /old (deleted)\n");
        let processes: Vec<_> = terminals.iter().map(|terminal| terminal.process).collect();
        assert_eq!(processes, [77, 12, 41]);
        assert_eq!(terminals[0].folder, "");
        assert_eq!(terminals[1].folder, "/old");
        assert_eq!(terminals[2].folder, "/srv/my app");
    }

    #[test]
    fn finds_what_runs_in_the_foreground() {
        let stat = "4242 (bash) S 4100 4242 4242 34817 5151 4194304 2290 ...";
        assert_eq!(foreground(stat), Some(5151));
        assert_eq!(foreground("4242 (my (odd) shell) S 1 2 3 4 77 0"), Some(77));
        assert_eq!(foreground("4242 (bash) S 1 2 3 0 -1 0"), None);
    }

    #[test]
    fn identifies_shells_only_when_sure() {
        let terminals = parse("1 10 /a\n2 20 /b\n3 30 /c\n");
        let mut shells = [None, Some(20), None];
        identify(&mut shells, &terminals);
        assert_eq!(shells, [Some(10), Some(20), Some(30)]);

        let mut closing = [Some(10), None];
        identify(&mut closing, &terminals);
        assert_eq!(closing, [Some(10), None]);
    }

    #[test]
    fn the_script_fits_in_single_quotes() {
        let script = LIST.strip_prefix("exec sh -c '").unwrap();
        assert!(!script.strip_suffix('\'').unwrap().contains(['\'', '\\']));
    }
}

# Creates a project folder with a first commit, and its GitHub repository if
# asked to. Runs on the host: sh -c <this> sh <name> <parent folder> <visibility>
#
# Answers with lines "ops-manager:<what>:<text>", which stand out from whatever
# the user's shell prints when it starts.

name=$1
parent=$2
visibility=$3
export GIT_TERMINAL_PROMPT=0 GH_PROMPT_DISABLED=1

say() {
    printf 'ops-manager:%s:%s\n' "$1" "$(printf '%s' "$2" | tr '\n' ' ')"
}

fail() {
    say error "$1"
    exit 0
}

# Everything that can be checked is, before creating anything.
command -v git >/dev/null || fail "git is not installed on this host"
if ! git config --get user.name >/dev/null || ! git config --get user.email >/dev/null; then
    fail "git does not know who you are on this host. Set it there with: git config --global user.name \"…\" and git config --global user.email \"…\""
fi
if [ "$visibility" != none ]; then
    command -v gh >/dev/null || fail "The GitHub command line tool, gh, is not installed on this host"
    gh auth status >/dev/null 2>&1 || fail "gh is not logged in to GitHub on this host. Run there: gh auth login"
fi
if ! mkdir -p -- "$parent" 2>/dev/null || ! cd -- "$parent" >/dev/null 2>&1; then
    fail "Cannot create the folder “$parent”"
fi
[ ! -e "$name" ] || fail "“$name” already exists in $parent"
if ! mkdir -- "$name" 2>/dev/null || ! cd -- "$name" >/dev/null 2>&1; then
    fail "Cannot create a folder in “$parent”"
fi

printf '# %s\n' "$name" >README.md
cat >.gitignore <<'END'
.env
.env.*
!.env.example
.claude/settings.local.json
.claude/worktrees/
END

commit() {
    git init -q &&
        git symbolic-ref HEAD refs/heads/main &&
        git add -A &&
        git commit -q -m "chore: initial commit"
}
output=$(commit 2>&1) || fail "$PWD was created, but git failed: $output"
say folder "$PWD"

[ "$visibility" != none ] || exit 0
output=$(gh repo create "$name" "--$visibility" --source . --remote origin --push 2>&1) ||
    say warning "The project is ready, but GitHub failed: $output"

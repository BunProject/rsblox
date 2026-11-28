#!/usr/bin/env bash
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

if [[ "${1:-}" == "--help" || $# -ne 1 ]]; then
    echo 'Usage: bash rustudio/tools/publish_github.sh "Commit message"'
    echo 'Stages non-ignored changes, commits them, and pushes the current branch to origin.'
    exit $(( $# == 1 ? 0 : 2 ))
fi

branch="$(git symbolic-ref --quiet --short HEAD)"
test -z "$(git diff --cached --name-only)" || { echo 'The index already contains staged changes; commit or unstage them first.' >&2; exit 1; }
git submodule update --init --recursive
test -z "$(git -C rustudio/upstream status --porcelain)" || { echo 'The upstream submodule has uncommitted changes.' >&2; exit 1; }
test "$(git -C rustudio/upstream rev-parse HEAD)" = 93fecde4f9de04f1aaf16ea1a50c43e6813c8285 || { echo 'The upstream submodule is not at the project-pinned revision.' >&2; exit 1; }
git fetch origin "$branch"
git merge-base --is-ancestor FETCH_HEAD HEAD || { echo 'The remote branch has changes that are not in the local branch; reconcile them before publishing.' >&2; exit 1; }
git add -A
git diff --cached --check
if ! git diff --cached --quiet; then
    git diff --cached --stat
    git commit -m "$1"
fi
git push origin "HEAD:refs/heads/$branch"
echo "Published $branch at $(git rev-parse --short HEAD)."

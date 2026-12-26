# Sourced first by every script of the round. Each variable is taken from the environment when set; with nothing set
# the round runs in the layout of ~/eck-build. Paths must be absolute. Nothing is exported: a script called by another
# sources this again.
ECK_BIN=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
: "${ECK_W:=$HOME/eck-build}"
: "${ECK_SRC:=${WT_TREE:+$WT_TREE/src}}" "${ECK_SRC:=$ECK_W/sync-src}"
: "${ECK_TARGET:=${WT_TREE:+$WT_TREE/target}}" "${ECK_TARGET:=$ECK_W/sync-target}"
: "${ECK_RUN:=${WT_TREE:+$WT_TREE/run}}" "${ECK_RUN:=$ECK_W}"

: "${ECK_REF_PINNED:=http://127.0.0.1:3590}" "${ECK_REF_PINNED_HOST:=localhost:${ECK_REF_PINNED##*:}}"
: "${ECK_REF_CLONE:=http://127.0.0.1:3480}" "${ECK_REF_CLONE_HOST:=localhost:${ECK_REF_CLONE##*:}}"
: "${ECK_REF_DISPOSABLE:=http://127.0.0.1:3540}" "${ECK_REF_DISPOSABLE_HOST:=localhost:${ECK_REF_DISPOSABLE##*:}}"
: "${ECK_REF_DISPOSABLE_PROJECT:=eck-crm-ref2740s}"
# the reference that was edited and then upgraded (evidence.sh)
: "${ECK_REF_EDITED:=http://127.0.0.1:3520}" "${ECK_REF_EDITED_HOST:=localhost:${ECK_REF_EDITED##*:}}"

# our gateways: base + offset, all inside base..base+19
: "${ECK_PORT_BASE:=3480}"
ECK_PORT_VLIVE2=$((ECK_PORT_BASE + 3))    # 3483
ECK_PORT_VREC2=$((ECK_PORT_BASE + 4))     # 3484
ECK_PORT_PTWIN=$((ECK_PORT_BASE + 5))     # 3485 (also the INDEX series of vrec2.sh)
ECK_PORT_SIGNIN=$((ECK_PORT_BASE + 8))    # 3488
ECK_PORT_BR_FB=$((ECK_PORT_BASE + 9))     # 3489
ECK_PORT_BR_VIEW=$((ECK_PORT_BASE + 11))  # 3491
ECK_PORT_BR_GB=$((ECK_PORT_BASE + 12))    # 3492
ECK_PORT_GBTWIN=$((ECK_PORT_BASE + 13))   # 3493
ECK_PORT_REPLAY=$((ECK_PORT_BASE + 14))   # 3494 (also row-rule.sh)
ECK_PORT_RECORDS=$((ECK_PORT_BASE + 15))  # 3495
ECK_PORT_WRITES=$((ECK_PORT_BASE + 16))   # 3496
ECK_PORT_EVIDENCE=$((ECK_PORT_BASE + 17)) # 3497
ECK_PORT_REFUSALS=$((ECK_PORT_BASE + 18)) # 3498
: "${ECK_PORT_SCREENS:=$((ECK_PORT_BASE + 19))}" # 3499

# suffix of docker container names and of the per-run key files under private/
: "${ECK_TAG:=}"
# ECK_PER_MINUTE has no default here: each script keeps its own pacing

# A run directory of its own starts empty and needs the few inputs that live among the logs and captures.
# Our gateways are then told apart from another run's by the path of their binary.
ECK_OURS=
if [ "$ECK_RUN" != "$ECK_W" ]; then
  ECK_OURS=$ECK_RUN/capture/writes/
  mkdir -p "$ECK_RUN"/logs "$ECK_RUN"/stores/{writes,edit,proof} "$ECK_RUN"/capture/{writes,vtw,browser}
  for f in logs/fin-control.json capture/browser/shell.sh; do
    [ -e "$ECK_RUN/$f" ] || [ ! -e "$ECK_W/$f" ] || cp -p "$ECK_W/$f" "$ECK_RUN/$f"
  done
fi
eck_pids() { if [ -z "$ECK_OURS" ]; then pgrep -x "$1"; else pgrep -f "^$ECK_OURS$1\$"; fi; }
# eck_fill <directory of a copied store>: a base store of state format 4 gets what formats 5 and 6 add, from its definitions.json;
# one of format 6 is only compared, nothing is written. Never on a base store itself: other trees copy it as it is.
eck_fill() {
  "$ECK_TARGET/debug/crm-import" --fill-definitions --to "$1/store" > "$ECK_RUN/logs/fill-$(basename "$1").log" 2>&1 ||
    { echo "eck_fill $1 failed:"; tail -5 "$ECK_RUN/logs/fill-$(basename "$1").log"; return 1; }
}

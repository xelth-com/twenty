#!/usr/bin/env bash
# box.sh <dir>: answers the twin's questions about the clone 3480 (WP-073): for <dir>/<n>.sql it waits until the reference's queues are
# empty, then runs the statement in the clone's database, read-only, into <n>.res. Reads only: LLEN/ZCARD/GET in redis, one READ ONLY transaction.
D=$1; SERVER=$(sudo -n docker ps --filter publish=3480 --format '{{.Names}}'); STACK=${SERVER%-server-1}; DB=$STACK-db-1; RD=$STACK-redis-1
[ -n "$STACK" ] && [ "$STACK" != "$SERVER" ] || { echo "no stack answers on 3480: '$SERVER'"; exit 1; }; echo "stack $STACK"
END=end-of-the-answer
# one session of each for the whole run: a docker exec per look costs seconds on a busy machine
coproc REDIS { sudo -n docker exec -i "$RD" redis-cli; }
exec 5<&"${REDIS[0]}" 6>&"${REDIS[1]}"
mkfifo "$D/psql.in" "$D/psql.out"
sudo -n docker exec -i "$DB" psql -U postgres -d default -qAt < "$D/psql.in" > "$D/psql.out" 2>&1 &
exec 8> "$D/psql.in" 7< "$D/psql.out"
until_end() { local line; while IFS= read -r line; do [ "$line" = "$END" ] && return 0; printf '%s\n' "$line"; done; return 1; }
redis() { { cat; echo "ECHO $END"; } >&6; until_end <&5; }
QUEUES=$(echo 'KEYS bull:*:meta' | redis | sed 's/^bull://;s/:meta$//')
[ -n "$QUEUES" ] || { echo "no queue is known"; exit 1; }
ASK=$(for q in $QUEUES; do echo "LLEN bull:$q:wait"; echo "LLEN bull:$q:active"; echo "LLEN bull:$q:paused"; echo "ZCARD bull:$q:prioritized"; done)
COUNT=$(for q in $QUEUES; do echo "GET bull:$q:id"; done); LATER=$(for q in $QUEUES; do echo "ZCARD bull:$q:delayed"; done)
total() { redis | awk '/^[0-9]+$/{s+=$1} END{print s+0}'; }
while [ ! -e "$D/stop" ]; do
  for f in "$D"/*.sql; do
    [ -e "$f" ] || { sleep 0.05; continue; }
    n=${f%.sql}; empty=0; polls=0
    # the reference queues a job right after it answers: a second, then three empty looks in a row
    sleep 1
    while [ $empty -lt 3 ] && [ $polls -lt 900 ]; do
      polls=$((polls + 1)); if [ "$(echo "$ASK" | total)" = 0 ]; then empty=$((empty + 1)); else empty=0; fi; sleep 0.2
    done
    { echo "{\"drained\":$([ $empty -ge 3 ] && echo true || echo false),\"polls\":$polls,\"jobs\":$(echo "$COUNT" | total),\"delayed\":$(echo "$LATER" | total)}"
      { cat "$f"; printf '\\echo %s\n' "$END"; } >&8; until_end <&7; x=$?; echo "exit $x"; } > "$n.tmp" 2>&1
    grep -q '^ERROR\|^FATAL' "$n.tmp" && sed -i '$s/.*/exit 1/' "$n.tmp"
    mv "$n.tmp" "$n.res"; rm "$f"
  done
done
exec 6>&- 8>&-

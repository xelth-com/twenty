#!/bin/sh
# Fixed-function collation oracle of the reference stack (demo data only).
# It runs no caller-supplied SQL or code: the input is data.
#
# stdin : one string per line, as the hex of its UTF-8 bytes
#         (an empty line is the empty string).
# order : prints the 1-based line numbers in the order in which Postgres
#         sorts the strings under the database's default collation;
#         strings that are equal byte for byte keep their input order.
# keys  : prints, per line, the hex of glibc's strxfrm() for the string
#         under en_US.utf8 (an aid for finding a difference; "order" is
#         the truth).
set -eu
MODE="${1:-}"
T=$(mktemp)
trap 'rm -f "$T"' EXIT
cat > "$T"
if grep -vqE '^([0-9a-fA-F]{2})*$' "$T"; then
  echo "collate.sh: a line is not hex of whole bytes" >&2
  exit 3
fi
cd /opt/eck-crm-ref/stack
C=$(sudo docker compose ps -q db)
case "$MODE" in
  order)
    sudo docker exec -i "$C" psql -U postgres -At -q -v ON_ERROR_STOP=1 \
      -c "create temp table t(i serial, h text, s text)" \
      -c "\\copy t(h) from pstdin" \
      -c "update t set s = convert_from(decode(h,'hex'),'UTF8')" \
      -c "select i from t order by s, i" < "$T"
    ;;
  keys)
    sudo docker exec -i "$C" perl -MPOSIX -e '
      setlocale(LC_ALL, "en_US.utf8") or die "no locale";
      while (<STDIN>) {
        chomp;
        my $s = pack("H*", $_);
        utf8::decode($s) or die "not UTF-8 on line $.";
        print unpack("H*", POSIX::strxfrm($s)), "\n";
      }' < "$T"
    ;;
  *)
    echo "usage: collate.sh order|keys  < hex-lines" >&2
    exit 2
    ;;
esac

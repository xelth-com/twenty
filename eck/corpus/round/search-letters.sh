#!/usr/bin/env bash
# search-letters.sh: the character classes behind crates/crm-search/data/letters.txt, asked of the reference's Postgres (SELECT only; REF_DB names the container), into
# $WT_TREE/out/letters. classes.txt: `<bits>|<first>|<last>`, 1 a letter, 2 a digit, 4 a space, 8 a character the parser joins to a word though it
# is none of those (`p_isspecial`), 16 an alphanumeric that is neither letter nor digit (none). lower.txt: `<code>|<code of its lower case>|<length>`.
# unacc.txt: `<code>|<unaccented>`, the check of data/unaccent.rules.
O=$WT_TREE/out/letters; mkdir -p $O; cd $O || exit 1
P() { sudo -n docker exec -i ${REF_DB:-eck-crm-ref2740r-db-1} psql -U postgres -d default -At; }
: > classes.txt; : > lower.txt; : > unacc.txt
for a in 1 32768 $(seq 65536 65536 1048576); do
  case $a in 1) b=32767;; 32768) b=65535;; *) b=$((a + 65535));; esac
  W="generate_series($a,$b) i where i not between 55296 and 57343"
  echo "with c as (select i, (chr(i) ~ '[[:alpha:]]')::int + 2*(chr(i) ~ '[[:digit:]]')::int + 4*(chr(i) ~ '[[:space:]]')::int + case when i > 127 and chr(i) !~ '[[:alnum:]]' and (select count(*) from ts_parse('default','a'||chr(i)||'b')) = 1 then 8 else 0 end + 16*(((chr(i) ~ '[[:alnum:]]') <> (chr(i) ~ '[[:alpha:][:digit:]]')))::int as k from $W), g as (select i,k,i-row_number() over (partition by k order by i) as d from c where k<>0) select k,min(i),max(i) from g group by k,d order by 2;" | P >> classes.txt
  echo "select i, ascii(lower(chr(i))), length(lower(chr(i))) from $W and lower(chr(i)) <> chr(i);" | P >> lower.txt
  echo "select i, unaccent_immutable(chr(i)) from $W and unaccent_immutable(chr(i)) <> chr(i);" | P >> unacc.txt
done
wc -l classes.txt lower.txt unacc.txt

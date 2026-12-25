#!/usr/bin/env bash
# search-words.sh: the words of the reference's search vectors (REF_DB names the database's container) with the number of records that hold each (SELECT only), a fixed sample for the
# generated cases of search-cases.mjs, to standard output. One line per word: `<object>|<class>|<records>|<word>`.
S=$(sudo -n docker exec ${REF_DB:-eck-crm-ref2740r-db-1} psql -U postgres -d default -At -c "select nspname from pg_namespace where nspname like 'workspace\_%' order by (select count(*) from pg_class where relnamespace = pg_namespace.oid) desc limit 1" < /dev/null)
for o in person company opportunity note task workspaceMember; do
  sudo -n docker exec -i ${REF_DB:-eck-crm-ref2740r-db-1} psql -U postgres -d default -At <<Q
with w as (select word, ndoc from ts_stat('select "searchVector" from "$S"."$o"') where word !~ '[|[:space:]]' and length(word) < 80),
k as (select word, ndoc, case when word ~ '@' then 'email' when word ~ '^[+0-9]+\$' then 'digits' when word ~ '[/]' then 'url' when word ~ '[-]' then 'hyphen' when word ~ '[.]' then 'dot' when word ~ '[^ -~]' then 'other' else 'word' end as c from w),
r as (select *, row_number() over (partition by c order by ndoc desc, word) as often, row_number() over (partition by c order by md5(word)) as any_of from k)
select '$o', c, ndoc, word from r where often <= 25 or any_of <= 45 order by c, ndoc desc, word;
Q
done

"""Rows of two directories of golden files that differ for the same input: compare-golden.py <old dir> <new dir>"""
import json
import os
import sys

old_dir, new_dir = sys.argv[1:3]


def rows(directory, name):
    with open(os.path.join(directory, name), encoding="utf-8") as file:
        found = json.load(file).get("rows", [])
    return {json.dumps([r.get("function"), r.get("fixture"), r["input"]]): r for r in found if "input" in r}


for name in sorted(os.listdir(new_dir)):
    if not name.endswith(".json") or name == "CURRENT_FAILURES.json" or not os.path.exists(os.path.join(old_dir, name)):
        continue
    old, new = rows(old_dir, name), rows(new_dir, name)
    changed = [key for key in old if key in new and json.dumps(old[key]) != json.dumps(new[key])]
    gone, added = len(old.keys() - new.keys()), len(new.keys() - old.keys())
    if not (changed or gone or added):
        continue
    print(f"{name}: {len(changed)} changed, {gone} gone, {added} new")
    shown = set()
    for key in changed:
        function = old[key].get("function")
        if function not in shown:
            shown.add(function)
            for row in (old[key], new[key]):
                print("   ", function, json.dumps(row.get("throws") or row.get("output"))[:240])

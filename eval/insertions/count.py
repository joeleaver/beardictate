# count.py <plain.tsv> <listed.tsv> <names.words>: how many words the list
# changed. Each .tsv is "<clip>\t<text>" per line: the same clips without
# the list and with it. Prints the word edits between the two, the names
# typed, and the clips changed (marks and case ignored).
import re, sys
def load(p): return dict(l.rstrip('\n').split('\t', 1) for l in open(p) if '\t' in l)
def words(s): return re.findall(r"[a-z0-9']+", s.lower())
def edits(a, b):
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        nxt = [i]
        for j, y in enumerate(b, 1): nxt.append(min(row[j] + 1, nxt[j - 1] + 1, row[j - 1] + (x != y)))
        row = nxt
    return row[-1]
plain, listed = load(sys.argv[1]), load(sys.argv[2])
names = {l.split(':')[0].strip().lower() for l in open(sys.argv[3]) if l.strip()}
e = sum(edits(words(plain[k]), words(t)) for k, t in listed.items())
n = sum(1 for t in listed.values() for w in words(t) if w in names)
c = sum(1 for k, t in listed.items() if words(t) != words(plain[k]))
print(f'edits {e} names {n} clips {c}/{len(listed)}')

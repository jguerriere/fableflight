"""Match YouTube accident-debrief videos to NTSB records, for the accident
globe's "Watch the debrief" links (assets/accident_videos.tsv).

Channels: Pilot Debrief (https://www.youtube.com/@pilot-debrief) and
blancolirio (https://www.youtube.com/@blancolirio). For each it reads the
channel's video list (the /videos page, then YouTube's own continuation
paging, the requests the web page itself makes; no API key, no account,
a plain "Mozilla/5.0" user agent and nothing else about who is asking),
then each video's watch page for its upload date and description.

A video is matched to a record, in this order:
  1. an NTSB case number (ERA23LA191) in the description or title, that is
     in the database;
  2. a US registration (N-number) in the title or description that is in
     the database: the record of that aircraft nearest before the upload
     date, if it is no more than four years before it, and if the N-number
     is in the title or the title names the record's city (a video often
     mentions other accidents in its description); rejected as ambiguous
     when that aircraft had another accident in the year before, when the
     N-numbers in one video point at different accidents, or when it
     disagrees with a case number;
  3. the make, a place and a date: a record within 120 days before the
     upload whose make and city both appear in the title. Never accepted:
     written to the needs-review file only.
Only (1) and (2) go into the bundled table, and of each video only its id,
title and channel name are kept (the description is read for matching and
thrown away).

To refresh (the downloads are cached in CACHE, so a second run is quick):
  python3 assets/mkvideos.py CACHE assets/ [--max-per-channel N]
It writes assets/accident_videos.tsv and CACHE/needs_review.tsv, and prints
how far back it got on each channel and the match counts.
"""
import gzip, json, os, re, sys, time, urllib.request, urllib.error, collections, datetime, hashlib

CHANNELS = [('pilot-debrief', 'Pilot Debrief'), ('blancolirio', 'blancolirio')]
UA = {'User-Agent': 'Mozilla/5.0'}

class Blocked(Exception):
    pass

def get(url, cache, data=None):
    key = hashlib.sha1((url + (data.decode() if data else '')).encode()).hexdigest()
    path = os.path.join(cache, key)
    if os.path.exists(path):
        return open(path, 'rb').read()
    for attempt in range(3):
        try:
            req = urllib.request.Request(url, data=data, headers=dict(UA, **({'Content-Type': 'application/json'} if data else {})))
            body = urllib.request.urlopen(req, timeout=40).read()
            open(path, 'wb').write(body)
            time.sleep(0.5)
            return body
        except urllib.error.HTTPError as e:
            # Too many requests: stop asking rather than hammer it.
            if e.code == 429:
                raise Blocked(url)
            print('  retry', url[:80], e, file=sys.stderr)
        except Exception as e:
            print('  retry', url[:80], e, file=sys.stderr)
        time.sleep(3 * (attempt + 1))
    return b''

def find(o, key):
    if isinstance(o, dict):
        for k, v in o.items():
            if k == key: yield v
            else: yield from find(v, key)
    elif isinstance(o, list):
        for v in o: yield from find(v, key)

def text(t):
    if not isinstance(t, dict): return ''
    if 'simpleText' in t: return t['simpleText']
    return ''.join(r.get('text', '') for r in t.get('runs', []))

def channel_videos(handle, cache, limit):
    page = get('https://www.youtube.com/@%s/videos' % handle, cache).decode('utf-8', 'replace')
    m = re.search(r'var ytInitialData = (\{.*?\});</script>', page)
    ver = re.search(r'"INNERTUBE_CLIENT_VERSION":"([^"]+)"', page).group(1)
    data = json.loads(m.group(1))
    out, seen, pages = [], set(), 1
    while True:
        # (older pages list videoRenderer items, current ones lockupViewModel)
        items = [(v.get('videoId'), text(v.get('title'))) for v in find(data, 'videoRenderer')]
        items += [(v.get('contentId'), v.get('metadata', {}).get('lockupMetadataViewModel', {}).get('title', {}).get('content', '')) for v in find(data, 'lockupViewModel') if 'VIDEO' in v.get('contentType', '')]
        for vid, title in items:
            if vid and vid not in seen:
                seen.add(vid)
                out.append((vid, title))
        # (the first continuation is the video grid's; others belong to other shelves)
        grids = list(find(data, 'richGridRenderer')) or list(find(data, 'appendContinuationItemsAction')) or [data]
        conts = [c['continuationEndpoint']['continuationCommand']['token'] for c in find(grids, 'continuationItemRenderer') if 'continuationCommand' in c.get('continuationEndpoint', {})]
        if not conts or len(out) >= limit:
            break
        body = json.dumps({'context': {'client': {'clientName': 'WEB', 'clientVersion': ver, 'hl': 'en', 'gl': 'US'}}, 'continuation': conts[0]}).encode()
        raw = get('https://www.youtube.com/youtubei/v1/browse?prettyPrint=false', cache, body)
        if not raw:
            print('  paging stopped after', pages, 'pages', file=sys.stderr)
            break
        data = json.loads(raw)
        pages += 1
    return out[:limit], pages, ver

MONTHS = {m: i + 1 for i, m in enumerate(['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'])}

def watch(vid, cache, ver):
    """A video's upload date (YYYYMMDD) and description, from the request
    YouTube's own watch page makes for them (its /next endpoint; the watch
    page itself answers this container with 429)."""
    body = json.dumps({'context': {'client': {'clientName': 'WEB', 'clientVersion': ver, 'hl': 'en', 'gl': 'US'}}, 'videoId': vid}).encode()
    raw = get('https://www.youtube.com/youtubei/v1/next?prettyPrint=false', cache, body)
    try: j = json.loads(raw)
    except ValueError: return None, ''
    date = None
    for d in find(j, 'dateText'):
        m = re.search(r'([A-Z][a-z]{2}) (\d{1,2}), (\d{4})', text(d))
        if m and m.group(1) in MONTHS:
            date = '%s%02d%02d' % (m.group(3), MONTHS[m.group(1)], int(m.group(2)))
            break
    desc = next((d.get('content', '') for d in find(j, 'attributedDescription') if isinstance(d, dict)), '')
    return date, desc

def load_db(path):
    lines = gzip.open(path, 'rt', encoding='utf-8').read().split('\n')
    n = int(lines[0].split('\t')[2])
    cols = {}
    for l in lines[1:]:
        if l:
            f = l.split('\t'); cols[f[0]] = f[1:]
    return [{k: v[i] for k, v in cols.items()} for i in range(n)]

def ordinal(s):
    try: return datetime.date(int(s[:4]), int(s[4:6]), max(1, int(s[6:8]))).toordinal()
    except ValueError: return 0

def days(a, b):
    return ordinal(a) - ordinal(b)

NTSB = re.compile(r'\b([A-Z]{3}\d{2}[A-Z]{2}\d{3})[A-Z]?\b', re.I)
NNUM = re.compile(r'\bN-?([1-9][0-9]{0,4}[A-HJ-NP-Z]{0,2})\b')

def main():
    cache, out = sys.argv[1], sys.argv[2]
    limit = int(sys.argv[sys.argv.index('--max-per-channel') + 1]) if '--max-per-channel' in sys.argv else 100000
    os.makedirs(cache, exist_ok=True)
    recs = load_db(os.path.join(out, 'accidents.tsv.gz'))
    for r in recs:
        r['ord'] = ordinal(r['date'])
    by_no = {r['ntsb_no']: r for r in recs}
    by_reg = collections.defaultdict(list)
    for r in recs:
        if r['reg']: by_reg[r['reg'].upper().replace('-', '')].append(r)
    confirmed, review, stats = [], [], collections.Counter()
    for handle, name in CHANNELS:
        vids, pages, ver = channel_videos(handle, cache, limit)
        dates = []
        for k, (vid, title) in enumerate(vids):
            try:
                date, desc = watch(vid, cache, ver)
            except Blocked:
                print('  %s: YouTube asked us to slow down (429) after %d of %d videos; stopping there' % (name, k, len(vids)))
                stats[name + ': not read (429)'] += len(vids) - k
                break
            if not date:
                stats[name + ': no watch page'] += 1
                continue
            dates.append(date)
            blob = title + '\n' + desc
            # 1. a case number
            nos = {m.upper() for m in NTSB.findall(blob)} & set(by_no)
            # 2. registrations
            regs = {'N' + m for m in NNUM.findall(blob)} & set(by_reg)
            picks, why = set(), []
            for reg in regs:
                cands = sorted((r for r in by_reg[reg] if days(date, r['date']) >= -2), key=lambda r: r['date'])
                if not cands: continue
                r = cands[-1]
                if days(date, r['date']) > 4 * 365:
                    why.append('%s: its last accident (%s) is over four years before the video' % (reg, r['ntsb_no']))
                    continue
                if len(cands) > 1 and days(r['date'], cands[-2]['date']) < 365:
                    why.append('%s: two accidents within a year (%s, %s)' % (reg, cands[-2]['ntsb_no'], r['ntsb_no']))
                    continue
                # Named only in the description, the aircraft may be another
                # accident the video mentions in passing: it must be in the
                # title, or the title must name the record's city.
                if reg not in title.replace('-', '') and not (len(r['city']) > 3 and re.search(r'\b%s\b' % re.escape(r['city'].lower()), title.lower())):
                    why.append('%s (%s) is only in the description, and the title does not name %s' % (reg, r['ntsb_no'], r['city'] or 'its city'))
                    continue
                picks.add(r['ntsb_no'])
            if len(nos) == 1:
                no = next(iter(nos))
                if picks and picks != {no}:
                    review.append((name, vid, date, title, no, 'case number and registration disagree: ' + ', '.join(sorted(picks))))
                    stats[name + ': review'] += 1
                else:
                    confirmed.append((no, vid, name, title, 'case number'))
                    stats[name + ': by case number'] += 1
                continue
            if len(nos) > 1:
                review.append((name, vid, date, title, ' '.join(sorted(nos)), 'several case numbers'))
                stats[name + ': review'] += 1
                continue
            if len(picks) == 1:
                confirmed.append((next(iter(picks)), vid, name, title, 'registration'))
                stats[name + ': by registration'] += 1
                continue
            if len(picks) > 1:
                review.append((name, vid, date, title, ' '.join(sorted(picks)), 'registrations point at different accidents'))
                stats[name + ': review'] += 1
                continue
            if why:
                review.append((name, vid, date, title, '', '; '.join(why)))
                stats[name + ': review'] += 1
                continue
            # 3. make + place + date: for a person to check, never bundled
            tl = title.lower()
            od = ordinal(date)
            hits = [r for r in recs if 0 <= od - r['ord'] <= 120 and r['city'] and len(r['city']) > 3 and r['make'] and r['make'].split()[0].lower() in tl and re.search(r'\b%s\b' % re.escape(r['city'].lower()), tl)]
            if hits:
                review.append((name, vid, date, title, ' '.join(r['ntsb_no'] for r in hits[:3]), 'make, place and date only'))
                stats[name + ': review'] += 1
            else:
                stats[name + ': no match'] += 1
        print('%s: %d videos over %d list pages, uploaded %s to %s' % (name, len(vids), pages, min(dates) if dates else '-', max(dates) if dates else '-'))
    # One row per (case, video); a case may have more than one video.
    seen, rows = set(), []
    for no, vid, ch, title, how in confirmed:
        if (no, vid) not in seen:
            seen.add((no, vid))
            rows.append((no, vid, ch, ' '.join(title.replace('\t', ' ').split()), how))
    with open(os.path.join(out, 'accident_videos.tsv'), 'w', encoding='utf-8') as f:
        f.write('# Video debriefs of NTSB investigations: ntsb_no, YouTube video id, channel, title (tab-separated).\n')
        f.write('# Built by assets/mkvideos.py; only matches confirmed by an NTSB number or a registration are listed.\n')
        for no, vid, ch, title, how in sorted(rows):
            f.write('%s\t%s\t%s\t%s\n' % (no, vid, ch, title))
    with open(os.path.join(cache, 'needs_review.tsv'), 'w', encoding='utf-8') as f:
        f.write('channel\tvideo\tuploaded\ttitle\tcandidates\twhy\n')
        for r in review:
            f.write('\t'.join(r) + '\n')
    print(len(rows), 'confirmed matches;', len(review), 'to review')
    for k, v in sorted(stats.items()): print('  %-40s %d' % (k, v))

if __name__ == '__main__':
    main()

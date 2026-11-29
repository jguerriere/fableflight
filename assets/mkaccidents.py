"""Build the bundled NTSB accident database (assets/accidents.tsv.gz and
assets/accident_text.tsv.gz) from the NTSB's own downloadable data.

Source: the NTSB aviation accident database, https://data.ntsb.gov/avdata
  avall.zip    investigations from 2008 on (refreshed monthly)
  Pre2008.zip  investigations from 1982 to 2007
Each holds one Microsoft Access file (avall.mdb, Pre2008.mdb). The schemas
are eadmspub.pdf and eadmspub_legacy.pdf on the same page. The download URL
of a file is
  https://data.ntsb.gov/avdata/FileDirectory/DownloadFile?fileID=C%3A%5Cavdata%5C<name>

To refresh (needs mdbtools for `mdb-export`, e.g. `apt-get install mdbtools`):
  curl -L -o avall.zip   '...fileID=C%3A%5Cavdata%5Cavall.zip'   && unzip avall.zip
  curl -L -o Pre2008.zip '...fileID=C%3A%5Cavdata%5CPre2008.zip' && unzip Pre2008.zip
  curl -L -o airports.csv https://davidmegginson.github.io/ourairports-data/airports.csv
  curl -L -o gaz.zip https://www2.census.gov/geo/docs/maps-data/data/gazetteer/2023_Gazetteer/2023_Gaz_place_national.zip && unzip gaz.zip
  python3 assets/mkaccidents.py avall.mdb Pre2008.mdb airports.csv 2023_Gaz_place_national.txt assets/
Keep all downloads outside the repository; only the two .tsv.gz files go in.

What the NTSB record says is copied, not rewritten: the probable cause is
kept word for word (whitespace runs, tabs and line breaks become single
spaces; nothing else is touched), findings are the NTSB's own finding texts
(2008 on) or the meanings of the NTSB's legacy codes as its code table spells
them (before 2008). No personal names are kept: the owner, operator and crew
fields are not read at all, and a probable cause that looks like it names a
person (an honorific followed by a name) is flagged so the game does not show
it (none did in the November 2026 data).

Facts about the data that the game relies on (checked against the
narratives, see the commit that added this file):
  * events.ev_date / ev_time are the UTC date and time (ev_tmzn says "UTC"),
    not local time as the data dictionary still says: in 95% of the records
    whose narrative gives a local time with its zone, ev_time is that time
    converted to UTC.
  * wx_temp and wx_dew_pt are degrees Fahrenheit (the dictionary says
    Celsius for wx_temp, but the values match the METARs in Fahrenheit).
  * Many pre-2008 altimeter settings are whole inches (29, 30), truncated;
    those are dropped rather than shown as a reading.
  * Unknown numbers are mostly stored as 0: a 0 wind direction, ceiling,
    gust or altimeter setting is read as "not recorded", and a temperature
    only when it and the dew point are both 0.
  * The 1980s records mostly carry the probable cause only as codes (no
    narr_cause text); those records are kept with status "coded" and their
    decoded findings.

Positions: the record's decimal latitude/longitude when it has them. When it
has none (about a quarter of the 1980s, a tenth since), or they are
impossible, or they lie more than 300 km from the airport the record names,
the position is approximated from the recorded airport (OurAirports, matched
by FAA/ICAO identifier and state), else from the recorded city and state (US
Census gazetteer, US places only), and flagged as approximate; failing both
the record has no position (it is kept, but cannot be drawn on the globe).

Both files are stored column by column (gzip finds far more to share
between neighbouring values of one field than between the fields of one
record): a "#" header line with the format, its version and the record
count, then one line per column, its name and then one tab-separated value
per investigation, in date order.
Output 1, accidents.tsv.gz: the structured fields (see COLUMNS), loaded when
the accident globe first opens.
Output 2, accident_text.tsv.gz: "F<TAB>id<TAB>text" lines, a table of the
finding and defining-event texts, then the columns "defining" (a text id),
"pc" (the probable cause, verbatim) and "findings" ("id:flag" pairs, flag C
cause, F factor, O an occurrence heading (before 2008), - neither, spaces
between them and "|" between aircraft). Loaded when a card first opens.
"""
import csv, gzip, io, re, subprocess, sys, collections, math

csv.field_size_limit(1 << 30)

COLUMNS = ['ntsb_no', 'date', 'time', 'lat', 'lon', 'pos', 'city', 'state', 'country', 'apt_rec', 'apt', 'apt_name', 'apt_dist',
           'type', 'make', 'model', 'category', 'reg', 'far', 'engines', 'eng_type', 'homebuilt', 'weight', 'injury', 'fatal', 'serious', 'minor',
           'uninjured', 'ground_fatal', 'damage', 'phase', 'wx', 'light', 'wind_dir', 'wind_kt', 'gust_kt', 'vis_sm', 'ceil_ft', 'ceil_cond',
           'sky_ft', 'sky_cond', 'temp_f', 'dew_f', 'altim', 'wx_station', 'wx_dist', 'wx_time', 'status', 'cause', 'n_aircraft', 'other_aircraft',
           'runway', 'elev_ft', 'flags']

# ---------------------------------------------------------------- cause categories
#
# One category per investigation, from the NTSB's own coding of what
# happened (never from the narrative's wording). The single place the
# mapping lives; src/accidents.rs has the same list as `Cause`.
CAUSES = ['loc', 'cfit', 'imc', 'engine', 'fuel', 'takeoff', 'landing', 'collision', 'weather', 'system', 'other', 'uncat']
#   loc        loss of control in flight
#   cfit       controlled flight into terrain
#   imc        VFR into IMC / spatial disorientation
#   engine     engine or powerplant failure / loss of power
#   fuel       fuel exhaustion, starvation or contamination
#   takeoff    takeoff: runway excursion, loss of control on the ground,
#              collision with an obstacle during the takeoff run
#   landing    landing: hard landing, runway excursion, gear, undershoot,
#              overshoot, loss of control on the ground on landing
#   collision  midair and other collisions (aircraft, objects, wires)
#   weather    turbulence, windshear, thunderstorm, icing
#   system     system, component or structural failure, fire
#   other      everything else the NTSB coded (including "undetermined")
#   uncat      no occurrence codes in the record at all
#
# 2008 on (Events_Sequence, Findings): the category of the defining event
# (Defining_ev = 1; else the first event), by its occurrence code (the last
# three digits of Occurrence_Code, "eventsoe_no"):
EVENT_CAT = {}
for c in (240, 241, 242, 243, 244, 245, 270, 271, 430, 500): EVENT_CAT[c] = 'loc'
EVENT_CAT[120] = 'cfit'
for c in (401, 402): EVENT_CAT[c] = 'imc'
for c in (130, 140, 340, 341, 342, 343): EVENT_CAT[c] = 'engine'
for c in (190, 191, 192, 193, 194): EVENT_CAT[c] = 'fuel'
for c in (250, 260): EVENT_CAT[c] = 'collision'
for c in (210, 360, 361, 362, 390, 400): EVENT_CAT[c] = 'weather'
for c in (150, 160, 170, 180, 330, 331, 332, 333, 334, 335, 336, 337, 338): EVENT_CAT[c] = 'system'
# On the ground or at the runway: takeoff or landing by the event's phase
# (takeoff, rejected takeoff → takeoff; approach, landing → landing; any
# other phase → collision for the collisions, other for the rest).
GROUND_EVENTS = {90, 91, 92, 93, 94, 95, 96, 97, 230, 231, 232, 300, 370, 380, 310, 320}
OBSTACLE_EVENTS = {200, 470, 490}
# Codes anywhere in the sequence that decide the category whatever the
# defining event was: a midair collision (250) first; then fuel (190-194),
# unless the defining event was a mechanical failure; then VFR into IMC or
# loss of visual reference (401, 402), or a finding of spatial disorientation
# or visual illusion (finding codes 02022025…, 02022015…) cited as a cause or
# factor, over the outcome categories (loss of control, CFIT, weather, other).
#
# Before 2008 (Occurrences, seq_of_events, legacy codes): the first
# occurrence's code (Occurrence_No 1, the start of the chain):
LEGACY_CAT = {}
for c in (100, 110, 250): LEGACY_CAT[c] = 'loc'
LEGACY_CAT[230] = 'cfit'
for c in (131, 350, 351, 352, 353, 354, 355): LEGACY_CAT[c] = 'engine'
for c in (220, 270, 271, 280): LEGACY_CAT[c] = 'collision'
for c in (240, 330, 410): LEGACY_CAT[c] = 'weather'
for c in (120, 130, 132, 140, 170, 171, 172): LEGACY_CAT[c] = 'system'
LEGACY_GROUND = {160, 190, 191, 192, 193, 194, 195, 196, 197, 198, 200, 231, 232, 260, 290, 300, 340, 380, 390, 310, 320}
# with the same overrides: a midair (270) anywhere; fuel when a finding has
# the modifier exhaustion, starvation or starvation/exhaustion (1131, 1183,
# 1296) on fuel (17001 FLUID,FUEL, 22204 FUEL SUPPLY, 22205 FUEL MANAGEMENT,
# 24012 FUEL CONSUMPTION CALCULATIONS, 15100-15199 FUEL SYSTEM) or the
# subject is 17001 with no modifier, unless the first occurrence was a
# mechanical failure (130-132, 351, 352); VFR into IMC (24015) or spatial
# disorientation (33400) cited as a cause or factor, over the outcome categories.
OUTCOME = {'loc', 'cfit', 'weather', 'other', 'uncat'}

# ---------------------------------------------------------------- phases
# Broad phase of flight, one letter: S standing, X taxi, T takeoff, C initial
# climb, E en route (climb to cruise, cruise, descent), M manoeuvring (and
# hover), A approach (and go-around), L landing, D emergency or uncontrolled
# descent (and emergency landings), O other, U unknown.
def phase_new(p):  # Events_Sequence phase_no
    try: p = int(p)
    except ValueError: return 'U'
    if p < 150: return 'O'
    if p < 250: return 'S'
    if p < 300: return 'X'
    if p < 350: return 'T'
    if p < 400: return 'C'
    if p < 450: return 'E'
    if p < 500: return 'M'
    if p < 550: return 'A'
    if p < 600: return 'L'
    if p < 700: return 'D'
    if p >= 990: return 'U'
    return 'O'

def phase_old(p):  # Occurrences Phase_of_Flight
    try: p = int(p)
    except ValueError: return 'U'
    if 500 <= p < 510: return 'S'
    if 510 <= p < 520: return 'X'
    if p == 522: return 'C'
    if 520 <= p < 530 or p == 575: return 'T'
    if p in (530, 531): return 'C' if p == 530 else 'E'
    if p in (540, 541, 542, 550, 551): return 'E'
    if p in (552, 553, 574, 576): return 'D'
    if 560 <= p < 570: return 'A'
    if 570 <= p < 580: return 'L'
    if 580 <= p < 600: return 'M'
    if p == 600: return 'O'
    return 'U'

# ---------------------------------------------------------------- helpers

def table(mdb, name):
    out = subprocess.run(['mdb-export', mdb, name], check=True, capture_output=True).stdout.decode('utf-8', 'replace')
    return csv.DictReader(io.StringIO(out, newline=''))

def clean(s):
    return ' '.join((s or '').replace('\t', ' ').split())

def num(s):
    try: return float(s)
    except (TypeError, ValueError): return None

def fmt(v, nd=0):
    if v is None: return ''
    s = '%.*f' % (nd, v)
    return s.rstrip('0').rstrip('.') if '.' in s else s

def dist_km(a, b, c, d):
    p1, p2 = math.radians(a), math.radians(c)
    h = math.sin((p2 - p1) / 2) ** 2 + math.cos(p1) * math.cos(p2) * math.sin(math.radians(d - b) / 2) ** 2
    return 12742.0 * math.asin(min(1.0, math.sqrt(h)))

NAMEY = re.compile(r'\b(Mr|Mrs|Ms|Miss|Dr)\.? [A-Z][a-z]+|\b(MR|MRS|MS)\.? [A-Z]{2,}')

def main():
    avall, pre, oa_csv, gaz, out = sys.argv[1:6]
    # OurAirports, for identifiers the records give; the game's own airport list for starts.
    oa = collections.defaultdict(list)
    for a in csv.DictReader(open(oa_csv, encoding='utf-8')):
        try: lat, lon = float(a['latitude_deg']), float(a['longitude_deg'])
        except ValueError: continue
        row = (a['ident'], lat, lon, a['iso_region'], a['iso_country'], num(a['elevation_ft']))
        for k in {a['ident'], a['local_code'], a['gps_code'], a['iata_code'], a['icao_code']}:
            if k: oa[k.upper()].append(row)
    game = set()
    for line in gzip.open(out.rstrip('/') + '/airports.tsv.gz', 'rt', encoding='utf-8'):
        f = line.split('\t')
        if f[0] == 'A': game.add(f[1])
    places = {}
    for r in csv.DictReader(open(gaz, encoding='utf-8'), delimiter='\t'):
        r = {k.strip(): v.strip() for k, v in r.items()}
        name = re.sub(r'\s+(city|town|village|borough|CDP|municipality|city and borough|plantation|comunidad|zona urbana|urban county|consolidated government.*|metropolitan government.*|unified government.*)$', '', r['NAME']).upper()
        places.setdefault((name, r['USPS']), (float(r['INTPTLAT']), float(r['INTPTLONG'])))

    def airport(code, state, country):
        code = (code or '').strip().upper()
        if not code or code in ('NONE', 'PVT', 'N/A', 'NA', 'UNK', 'PRIVATE'): return None
        rows = oa.get(code, []) + oa.get('K' + code, []) + oa.get('P' + code, [])
        if country == 'USA':
            rows = [r for r in rows if r[4] == 'US' and (not state or r[3] == 'US-' + state)]
        if not rows: return None
        best = rows[0]
        for r in rows:
            if r[0] in game: best = r; break
        return best

    ct = {}
    for r in table(pre, 'ct_seqevt'):
        ct[r['code'].strip()] = clean(r['meaning'])

    recs = {}
    stats = collections.Counter()
    finding_ids = {}
    def fid(text):
        if text not in finding_ids: finding_ids[text] = len(finding_ids)
        return finding_ids[text]

    for mdb, era in ((avall, 'new'), (pre, 'old')):
        print('reading', mdb, file=sys.stderr)
        adm = {r['ev_id']: r['rec_stat'] for r in table(mdb, 'NTSB_Admin')}
        ac = collections.defaultdict(list)
        for r in table(mdb, 'aircraft'):
            ac[r['ev_id']].append(r)
        eng = collections.defaultdict(list)
        for r in table(mdb, 'engines'):
            eng[(r['ev_id'], r['Aircraft_Key'])].append(r)
        pc = collections.defaultdict(list)
        for r in table(mdb, 'narratives'):
            t = clean(r['narr_cause'])
            if t and t not in pc[r['ev_id']]: pc[r['ev_id']].append(t)
        evseq = collections.defaultdict(list)
        for r in table(mdb, 'Events_Sequence'):
            evseq[r['ev_id']].append(r)
        finds = collections.defaultdict(list)
        for r in table(mdb, 'Findings'):
            finds[r['ev_id']].append(r)
        occ = collections.defaultdict(list)
        soe = collections.defaultdict(list)
        if era == 'old':
            for r in table(mdb, 'Occurrences'):
                occ[r['ev_id']].append(r)
            for r in table(mdb, 'seq_of_events'):
                soe[r['ev_id']].append(r)
        for e in table(mdb, 'events'):
            k = e['ev_id']
            if k in recs: stats['duplicate ev_id'] += 1; continue
            planes = sorted(ac.get(k, []), key=lambda a: int(a['Aircraft_Key'] or 0))
            a = planes[0] if planes else {}
            key = a.get('Aircraft_Key', '1')
            en = sorted(eng.get((k, key), []), key=lambda x: x['eng_no'])
            # date and time (UTC, see the top)
            m = re.match(r'(\d+)/(\d+)/(\d+)', e['ev_date'])
            if not m: stats['no date'] += 1; continue
            year = int(e['ev_year']) if e['ev_year'].strip().isdigit() else (1900 + int(m.group(3)) if int(m.group(3)) > 30 else 2000 + int(m.group(3)))
            date = '%04d%02d%02d' % (year, int(m.group(1)), int(m.group(2)))
            t = e['ev_time'].strip()
            time = '%04d' % int(t) if t.isdigit() and int(t) % 100 < 60 and int(t) < 2400 else ''
            state = e['ev_state'].strip().upper()
            country = e['ev_country'].strip().upper()
            city = clean(e['ev_city'])
            apt_rec = clean(e['ev_nr_apt_id']).upper()
            ap = airport(apt_rec, state, country)
            # position
            lat, lon = num(e['dec_latitude']), num(e['dec_longitude'])
            pos = 'E' if e['latlong_acq'].strip() == 'EST' else 'M'
            if lat is None or lon is None or abs(lat) > 90 or abs(lon) > 180 or (abs(lat) < 1e-6 and abs(lon) < 1e-6):
                lat = lon = None
            elif ap and dist_km(lat, lon, ap[1], ap[2]) > 300:
                stats['position conflicts with its airport'] += 1
                lat = lon = None
            if lat is None:
                if ap:
                    lat, lon, pos = ap[1], ap[2], 'A'
                elif country == 'USA' and (city.upper(), state) in places:
                    (lat, lon), pos = places[(city.upper(), state)], 'C'
                else:
                    pos = ''
            stats['pos ' + (pos or 'none')] += 1
            # what happened: the category and the phase
            flags = ''
            seq = sorted(evseq.get(k, []), key=lambda r: (int(r['Aircraft_Key'] or 0), int(r['Occurrence_No'] or 0)))
            cause, phase, defining = 'uncat', 'U', ''
            fs = sorted(finds.get(k, []), key=lambda r: (int(r['Aircraft_Key'] or 0), int(r['finding_no'] or 0)))
            if seq:
                d = next((r for r in seq if r['Defining_ev'].strip() in ('1', 'True', 'TRUE')), seq[0])
                defining = clean(d['Occurrence_Description'])
                code = int(d['eventsoe_no'] or -1) if (d['eventsoe_no'] or '').strip().isdigit() else int(d['Occurrence_Code'][-3:] or -1)
                phase = phase_new(d['phase_no'] or d['Occurrence_Code'][:3])
                if code in GROUND_EVENTS or code in OBSTACLE_EVENTS:
                    cause = 'takeoff' if phase == 'T' else 'landing' if phase in 'AL' else 'collision' if code in OBSTACLE_EVENTS else 'other'
                else:
                    cause = EVENT_CAT.get(code, 'other')
                codes = {int(r['Occurrence_Code'][-3:]) for r in seq if r['Occurrence_Code'][-3:].isdigit()}
                cited = lambda r: r.get('cm_inPc', r.get('cm_inPC', '')).strip() in ('T', 'TRUE', '1') or r['Cause_Factor'].strip() in ('C', 'F')
                disor = any(r['finding_code'][:8] in ('02022025', '02022015') and cited(r) for r in fs)
                if 250 in codes: cause = 'collision'
                elif codes & {190, 191, 192, 193, 194} and cause not in ('system',): cause = 'fuel'
                elif (codes & {401, 402} or disor) and cause in OUTCOME: cause = 'imc'
            elif occ.get(k):
                o = sorted(occ[k], key=lambda r: (int(r['Aircraft_Key'] or 0), int(r['Occurrence_No'] or 0)))
                d = o[0]
                code = int(d['Occurrence_Code']) if d['Occurrence_Code'].strip().isdigit() else -1
                phase = phase_old(d['Phase_of_Flight'])
                defining = '%s, %s' % (ct.get(str(code), str(code)), ct.get(d['Phase_of_Flight'].strip(), ''))
                if code in LEGACY_GROUND:
                    cause = 'takeoff' if phase == 'T' else 'landing' if phase in 'AL' else 'collision' if code in (310,) and phase != 'X' else 'other'
                else:
                    cause = LEGACY_CAT.get(code, 'other')
                codes = {int(r['Occurrence_Code']) for r in o if r['Occurrence_Code'].strip().isdigit()}
                ev_soe = soe.get(k, [])
                subj = lambda r: int(r['Subj_Code']) if r['Subj_Code'].strip().isdigit() else -1
                modi = lambda r: int(r['Modifier_Code']) if r['Modifier_Code'].strip().isdigit() else -1
                fuel = any((subj(r) in (17001, 22204, 22205, 24012) or 15100 <= subj(r) < 15200) and modi(r) in (1131, 1183, 1296) or (subj(r) == 17001 and modi(r) in (0, -1)) for r in ev_soe)
                cited = lambda r: r['Cause_Factor'].strip().upper() in ('C', 'F')
                disor = any(subj(r) in (24015, 33400) and cited(r) for r in ev_soe)
                if 270 in codes: cause = 'collision'
                elif fuel and code not in (130, 131, 132, 351, 352): cause = 'fuel'
                elif disor and cause in OUTCOME: cause = 'imc'
            stats['cause ' + cause] += 1
            # findings, for the debrief
            flist = []
            if fs:
                by = collections.defaultdict(list)
                for r in fs:
                    txt = clean(re.sub(r' - [CF]$', '', r['finding_description'].strip()))
                    cf = r['Cause_Factor'].strip().upper()
                    inpc = r.get('cm_inPc', r.get('cm_inPC', '')).strip().upper() in ('T', 'TRUE', '1')
                    flag = cf if cf in ('C', 'F') else ('C' if inpc else '-')
                    by[r['Aircraft_Key']].append('%d:%s' % (fid(txt), flag))
                flist = [' '.join(v) for _, v in sorted(by.items())]
            elif soe.get(k):
                by = collections.defaultdict(list)
                rows = sorted(soe[k], key=lambda r: (int(r['Aircraft_Key'] or 0), int(r['Occurrence_No'] or 0), int(r['seq_event_no'] or 0)))
                omap = {(r['Aircraft_Key'], r['Occurrence_No']): r for r in occ.get(k, [])}
                last = None
                for r in rows:
                    on = (r['Aircraft_Key'], r['Occurrence_No'])
                    if on != last and on in omap:
                        oc = omap[on]
                        by[r['Aircraft_Key']].append('%d:O' % fid('Occurrence #%s: %s · %s' % (oc['Occurrence_No'], ct.get(oc['Occurrence_Code'].strip(), oc['Occurrence_Code']), ct.get(oc['Phase_of_Flight'].strip(), ''))))
                        last = on
                    parts = [ct.get(r['Subj_Code'].strip(), r['Subj_Code'].strip())]
                    for c in (r['Modifier_Code'].strip(), r['Person_Code'].strip()):
                        if c and c != '0' and ct.get(c): parts.append(ct[c])
                    cf = r['Cause_Factor'].strip().upper()
                    by[r['Aircraft_Key']].append('%d:%s' % (fid(' - '.join(parts)), cf if cf in ('C', 'F') else '-'))
                flist = [' '.join(v) for _, v in sorted(by.items())]
            # status of the investigation
            causes = pc.get(k, [])
            text = ' / '.join(causes)
            if text and NAMEY.search(text):
                flags += 'N'
                stats['probable cause hidden (looks like a name)'] += 1
            rs = adm.get(k, '').strip()
            if text: status = 'final'
            elif rs == 'P': status = 'prelim'
            elif e['invest_agy'].strip() == 'O': status = 'foreign'
            elif flist and era == 'old': status = 'coded'
            else: status = 'none'
            stats['status ' + status] += 1
            # injuries
            def inj(f):
                v = num(e[f]); return int(v) if v is not None else 0
            fatal = inj('inj_tot_f')
            hi = e['ev_highest_injury'].strip().upper()
            if not hi:
                hi = 'FATL' if fatal else 'SERS' if inj('inj_tot_s') else 'MINR' if inj('inj_tot_m') else 'NONE' if inj('inj_tot_n') else ''
            # weather as recorded (0 is mostly "not recorded", see the top)
            wd = num(e['wind_dir_deg']); wk = num(e['wind_vel_kts']); gk = num(e['gust_kts'])
            wind_dir = fmt(wd) if wd and 0 < wd <= 360 else ('VRB' if e['wind_vel_ind'].strip().upper() in ('V', 'LVAR') else '')
            wind_kt = fmt(wk) if wk is not None and e['wind_vel_kts'].strip() != '' else ('0' if e['wind_vel_ind'].strip().upper() == 'CALM' else '')
            gust = fmt(gk) if gk and gk > 0 else ''
            vis = num(e['vis_sm']); vis = fmt(vis, 2) if vis is not None and e['vis_sm'].strip() != '' and vis > 0 else ''
            cc = e['sky_cond_ceil'].strip().upper(); ch = num(e['sky_ceil_ht'])
            ceil = fmt(ch) if ch and ch > 0 and cc not in ('', 'NONE', 'UNK') else ''
            cc = cc if cc not in ('UNK',) else ''
            sc = e['sky_cond_nonceil'].strip().upper(); sh = num(e['sky_nonceil_ht'])
            sky = fmt(sh) if sh and sh > 0 else ''
            sc = sc if sc not in ('UNK',) else ''
            tf, df = num(e['wx_temp']), num(e['wx_dew_pt'])
            if (tf in (None, 0.0)) and (df in (None, 0.0)): tf = df = None
            alt = num(e['altimeter']); alt = fmt(alt, 2) if alt and 25 < alt < 33 and alt != int(alt) else ''
            wx = e['wx_cond_basic'].strip().upper()
            wx = wx if wx in ('VMC', 'IMC') else ''
            light = e['light_cond'].strip().upper()
            light = light if light in ('DAYL', 'DAWN', 'DUSK', 'NITE', 'NDRK', 'NBRT') else ''
            elev = num(e['apt_elev']) or (ap[5] if ap and ap[5] is not None and pos in ('A',) else None) or num(e['wx_obs_elev'])
            # the aircraft
            n_eng = num(a.get('num_eng')) if a.get('num_eng', '').strip() else (len(en) if en else None)
            others = '; '.join(clean('%s %s' % (p['acft_make'], p['acft_model'])) for p in planes[1:])
            far = a.get('far_part', '').strip().upper()
            weight = num(a.get('cert_max_gr_wt'))
            rwy = clean(a.get('rwy_num', '')).upper()
            if rwy in ('0', '00', 'UNK', 'N/A', 'NONE'): rwy = ''
            row = [e['ntsb_no'].strip(), date, time, fmt(lat, 4), fmt(lon, 4), pos, city, state, country, apt_rec, ap[0] if ap and ap[0] in game else '',
                   clean(e['apt_name']), fmt(num(e['apt_dist']), 1) if num(e['apt_dist']) else '',
                   e['ev_type'].strip().upper(), clean(a.get('acft_make', '')), clean(a.get('acft_model', '')), a.get('acft_category', '').strip().upper(),
                   clean(a.get('regis_no', '')).upper(), far, fmt(n_eng), (en[0]['eng_type'].strip().upper() if en else ''), a.get('homebuilt', '').strip().upper(),
                   fmt(weight) if weight else '', hi, str(fatal), str(inj('inj_tot_s')), str(inj('inj_tot_m')), str(inj('inj_tot_n')), str(inj('inj_f_grnd')),
                   a.get('damage', '').strip().upper(), phase, wx, light, wind_dir, wind_kt, gust, vis, ceil, cc, sky, sc, fmt(tf), fmt(df), alt,
                   clean(e['wx_obs_fac_id']).upper(), fmt(num(e['wx_obs_dist']), 1) if num(e['wx_obs_dist']) else '', '%04d' % int(e['wx_obs_time']) if e['wx_obs_time'].strip().isdigit() and 0 < int(e['wx_obs_time']) < 2400 else '',
                   status, cause, str(len(planes)), others, rwy, fmt(elev) if elev else '', flags]
            assert len(row) == len(COLUMNS)
            recs[k] = (row, text, defining, '|'.join(flist))
    rows = sorted(recs.values(), key=lambda r: (r[0][1], r[0][2], r[0][0]))
    # Column by column (gzip finds far more to share between neighbouring
    # values of one field than between the fields of one record).
    idx = '#fableflight-accidents\t1\t%d\n' % len(rows) + ''.join(name + '\t' + '\t'.join(r[0][i] for r in rows) + '\n' for i, name in enumerate(COLUMNS))
    defs = 'defining\t' + '\t'.join(str(fid(r[2])) if r[2] else '' for r in rows) + '\n'
    txt = '#fableflight-accident-text\t1\t%d\n' % len(rows) + ''.join('F\t%d\t%s\n' % (i, t) for t, i in sorted(finding_ids.items(), key=lambda x: x[1]))
    txt += defs
    txt += 'pc\t' + '\t'.join('' if 'N' in r[0][-1] else r[1] for r in rows) + '\n'
    txt += 'findings\t' + '\t'.join(r[3] for r in rows) + '\n'
    a = gzip.compress(idx.encode('utf-8'), 9, mtime=0)
    b = gzip.compress(txt.encode('utf-8'), 9, mtime=0)
    open(out.rstrip('/') + '/accidents.tsv.gz', 'wb').write(a)
    open(out.rstrip('/') + '/accident_text.tsv.gz', 'wb').write(b)
    print(len(rows), 'investigations;', len(finding_ids), 'finding texts;', 'index', len(a), 'bytes,', 'text', len(b), 'bytes')
    for k, v in sorted(stats.items()): print('  %-45s %d' % (k, v))

if __name__ == '__main__':
    main()

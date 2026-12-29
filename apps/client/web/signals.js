const REASON_TEXT = {
  timeout_calendar_not_covered: 'kalender timeout belum mencakup tanggal ini',
  direction_unchanged: 'arah sinyal belum berubah',
  initial_direction: 'arah sinyal pertama',
  quote_unavailable: 'quote belum tersedia',
  exit_kind_signal_reversal_has_no_fixed_tp: 'EWMAC keluar lewat pembalikan sinyal, jadi tidak ada take profit tetap',
  exit_kind_signal_reversal_replaces_net_rr_with_od21_substitute: 'EWMAC keluar lewat pembalikan sinyal, jadi net RR diganti OD-21 cost gate',
  no_supporting_evidence_recorded: 'tidak ada bukti pendukung yang tercatat',
  no_opposing_evidence_recorded: 'tidak ada bukti penentang yang tercatat',
  no_trailing_or_partial_variant_active: 'tidak ada trailing atau partial yang aktif',
  portfolio_risk_assessment_not_provided: 'penilaian risiko portofolio belum tersedia',
  account_rejected_or_not_sized: 'akun ditolak atau ukuran posisi tidak dihitung',
  'risk_not_approved_no_position_sized (REJECT)': 'risiko tidak disetujui, ukuran posisi tidak dihitung (REJECT)',
  swap_unit_unverified_or_unavailable: 'unit swap belum terverifikasi atau tidak tersedia',
  cost_atr_ratio_unavailable: 'rasio biaya terhadap ATR belum tersedia',
  total_cost_unavailable: 'total biaya belum tersedia',
  saksi_track_record_unavailable_until_c05: 'rekam jejak SAKSI belum tersedia sampai C05',
  proposal_not_rejected: 'proposal tidak ditolak',
  swap_unit_unverified: 'unit swap belum terverifikasi',
  signal_card_tidak_tersedia: 'Signal Card per akun belum tersedia',
  'field tidak dikirim engine': 'field tidak dikirim engine',
};

const STATUS_CLASS = {
  CLEAR: 'g',
  WARNING: 'o',
  LOCKOUT: 'r',
  ALLOW: 'g',
  REDUCE: 'o',
  REJECT: 'r',
  HALT: 'r',
};

const ov = document.getElementById('ov');
const ovBody = document.getElementById('ovBody');
const ovS = document.getElementById('ovS');
const originLabel = document.getElementById('originLabel');
const modeEl = document.getElementById('mode');
const symName = document.getElementById('symName');
const tzGroup = document.getElementById('tz');
const tzButtons = Array.from(tzGroup.querySelectorAll('button[data-tz]'));

let state = 'loading';
let lastData = null;
let lastDataAt = null;
let selectedKey = null;
let tzMode = 'local';
let requestSeq = 0;

function h(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props || {})) {
    if (value === null || value === undefined || value === false) continue;
    if (key === 'class') node.className = value;
    else if (key === 'text') node.textContent = value;
    else if (key === 'dataset') {
      for (const [dk, dv] of Object.entries(value)) {
        if (dv !== null && dv !== undefined) node.dataset[dk] = String(dv);
      }
    } else if (key === 'attrs') {
      for (const [ak, av] of Object.entries(value)) {
        if (av === null || av === undefined || av === false) continue;
        node.setAttribute(ak, av === true ? '' : String(av));
      }
    } else if (key === 'on') {
      for (const [ev, fn] of Object.entries(value)) node.addEventListener(ev, fn);
    } else {
      node.setAttribute(key, value === true ? '' : String(value));
    }
  }
  appendChildren(node, children);
  return node;
}

function appendChildren(node, children) {
  for (const child of children.flat(Infinity)) {
    if (child === null || child === undefined || child === false) continue;
    if (typeof child === 'string' || typeof child === 'number') {
      node.appendChild(document.createTextNode(String(child)));
    } else {
      node.appendChild(child);
    }
  }
}

function reasonText(reason) {
  if (reason === null || reason === undefined || reason === '') return 'alasan tidak diberikan';
  const raw = String(reason);
  const mapped = REASON_TEXT[raw];
  return mapped ? `${mapped} (${raw})` : raw;
}

function originText(value) {
  if (value === null || value === undefined || value === '') return 'tidak ada';
  const raw = String(value);
  if (raw === 'synthetic_fixture') return 'DATA SINTETIS';
  if (raw === 'reconstructed_historical') return 'RIWAYAT PROVIDER';
  if (raw === 'forward_recorded') return 'DIREKAM LANGSUNG';
  return raw;
}

function activationRoleLabel(role) {
  if (role === null || role === undefined || role === '') return null;
  const raw = String(role);
  if (raw === 'pre_activation_replay') return 'PUTAR ULANG';
  if (raw === 'forward') return 'RESMI';
  return raw;
}

// Replay decisions are never assessed per account (P0B-05); say so instead of a bare "tidak ada".
function noAssessmentText(decision, fallback) {
  return decision && decision.activation_role === 'pre_activation_replay' ? 'tidak dinilai: putar ulang' : fallback;
}

function sortSignals(signals) {
  return signals.slice().sort((a, b) => {
    const ta = a && a.decision && a.decision.decision_time ? a.decision.decision_time : '';
    const tb = b && b.decision && b.decision.decision_time ? b.decision.decision_time : '';
    if (tb > ta) return 1;
    if (tb < ta) return -1;
    const ia = a && a.decision && a.decision.instrument ? String(a.decision.instrument) : '';
    const ib = b && b.decision && b.decision.instrument ? String(b.decision.instrument) : '';
    return ia.localeCompare(ib, 'en', {sensitivity: 'base'});
  });
}

function originTextForData(data) {
  const origins = new Set();
  const signals = data && Array.isArray(data.signals) ? data.signals : [];
  for (const signal of signals) {
    if (signal && signal.decision && signal.decision.data_origin) {
      origins.add(String(signal.decision.data_origin));
    }
    const accounts = signal && Array.isArray(signal.accounts) ? signal.accounts : [];
    for (const account of accounts) {
      if (account && account.data_origin) origins.add(String(account.data_origin));
    }
  }
  if (!origins.size) return 'tidak ada';
  return Array.from(origins).map(originText).join(', ');
}

function localZoneName() {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || 'lokal';
  } catch {
    return 'lokal';
  }
}

function formatTime(iso) {
  if (iso === null || iso === undefined || iso === '') return 'tidak ada';
  const raw = String(iso);
  const date = new Date(raw);
  if (Number.isNaN(date.getTime())) return raw;
  const options = {
    day: '2-digit',
    month: 'short',
    year: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  };
  if (tzMode === 'utc') options.timeZone = 'UTC';
  try {
    return new Intl.DateTimeFormat('id-ID', options).format(date);
  } catch {
    return raw;
  }
}

function tzLabel() {
  return tzMode === 'utc' ? 'UTC' : `waktu lokal (${localZoneName()})`;
}

function fieldValue(field) {
  if (field && typeof field === 'object' && 'status' in field) {
    if ((field.status === 'available' || field.status === 'known') && field.value !== null && field.value !== undefined && typeof field.value !== 'object') {
      return String(field.value);
    }
    return null;
  }
  if (field === null || field === undefined || typeof field === 'object') return null;
  return String(field);
}

function fieldReason(field, fallback) {
  if (field && typeof field === 'object' && field.reason !== null && field.reason !== undefined && field.reason !== '') {
    return String(field.reason);
  }
  if (field && typeof field === 'object' && field.status) return `status ${field.status}`;
  return fallback || 'field tidak dikirim engine';
}

function statusTag(value) {
  const raw = value === null || value === undefined || value === '' ? 'tidak ada' : String(value);
  return h('span', {class: `bg ${STATUS_CLASS[raw] || ''}`.trim(), text: raw});
}

function promotionText(value) {
  return value === null || value === undefined || value === '' ? 'tidak ada' : String(value).toUpperCase();
}

function promotionClass(value) {
  return String(value || '').toLowerCase() === 'research' ? 'b' : '';
}

function decisionLabel(decision, candidate) {
  if (candidate && candidate.direction) return String(candidate.direction);
  const raw = decision && decision.decision ? String(decision.decision) : '';
  if (raw.startsWith('ABSTAIN')) return 'ABSTAIN';
  if (raw === 'SIGNAL_CANDIDATE') {
    if (decision && decision.direction_after) return String(decision.direction_after);
    if (decision && decision.direction_before) return String(decision.direction_before);
  }
  return raw || 'tidak ada';
}

function decisionClass(label) {
  if (label === 'LONG') return 'up';
  if (label === 'SHORT') return 'down';
  return 'muted';
}

function makeSummary() {
  const summary = h('div', {class: 'summary mono'});
  const notes = [];

  function addText(label, text) {
    summary.appendChild(h('div', {}, h('span', {text: label}), h('span', {text: String(text)})));
  }

  function addNode(label, node) {
    summary.appendChild(h('div', {}, h('span', {text: label}), h('span', {}, node)));
  }

  function addField(label, field, opts = {}) {
    const value = fieldValue(field);
    if (value !== null) addText(label, opts.format ? opts.format(value) : value);
    else {
      addText(label, 'tidak ada');
      notes.push({label, reason: fieldReason(field, opts.fallback)});
    }
  }

  function addPlain(label, value, fallback = 'field tidak dikirim engine') {
    if (value === null || value === undefined || value === '') {
      addText(label, 'tidak ada');
      notes.push({label, reason: fallback});
    } else if (Array.isArray(value)) {
      if (!value.length) {
        addText(label, 'tidak ada');
        notes.push({label, reason: fallback});
      } else {
        addText(label, value.map((item) => String(item)).join(', '));
      }
    } else {
      addText(label, String(value));
    }
  }

  function addTime(label, iso, fallback = 'waktu tidak dikirim engine') {
    if (iso === null || iso === undefined || iso === '') {
      addText(label, 'tidak ada');
      notes.push({label, reason: fallback});
    } else {
      addText(label, formatTime(iso));
    }
  }

  return {summary, notes, addText, addNode, addField, addPlain, addTime};
}

function appendNotes(parent, notes) {
  for (const note of notes) {
    parent.appendChild(h('p', {
      class: 'ai-note',
      text: `${note.label}: tidak ada karena ${reasonText(note.reason)}.`,
    }));
  }
}

function parseCard(account) {
  if (!account) return null;
  let raw = account.signal_card_json;
  if (!raw && account.proposal_json) {
    try {
      const proposal = typeof account.proposal_json === 'string' ? JSON.parse(account.proposal_json) : account.proposal_json;
      raw = proposal && proposal.card;
    } catch {
      raw = null;
    }
  }
  if (!raw) return null;
  if (typeof raw === 'object') return raw;
  try {
    return JSON.parse(raw);
  } catch {
    return null;
  }
}

const TRIAL_TITLES = {
  full: 'Swap penuh (konfigurasi utama)',
  zero: 'Swap nol (eksploratif)',
};
const TRIAL_ORDER = {full: 0, zero: 1, unknown: 2};

function trialMeta(account, trials) {
  const hash = account && account.trial_hash_sha256 !== null && account.trial_hash_sha256 !== undefined
    ? String(account.trial_hash_sha256)
    : '';
  const map = trials && typeof trials === 'object' && !Array.isArray(trials) ? trials : null;
  const entry = map && hash && Object.prototype.hasOwnProperty.call(map, hash) ? map[hash] : null;
  const mode = entry && typeof entry === 'object' && typeof entry.swap_mode === 'string' ? entry.swap_mode : null;
  if (mode === 'full' || mode === 'zero') {
    return {
      key: `known:${hash}`,
      kind: mode,
      title: TRIAL_TITLES[mode],
      hash,
      costModel: typeof entry.cost_model_version === 'string' ? entry.cost_model_version : '',
      known: true,
    };
  }
  const short = hash ? hash.slice(0, 8) : 'tidak ada';
  return {
    key: `unknown:${hash}`,
    kind: 'unknown',
    title: `Trial tidak dikenal · ${short}`,
    hash,
    costModel: '',
    known: false,
  };
}

function groupAccountsByTrial(accounts, trials) {
  const groups = [];
  const byKey = new Map();
  for (const account of accounts) {
    const meta = trialMeta(account, trials);
    let group = byKey.get(meta.key);
    if (!group) {
      group = {...meta, accounts: []};
      byKey.set(meta.key, group);
      groups.push(group);
    }
    group.accounts.push(account);
  }
  return groups.sort((a, b) => TRIAL_ORDER[a.kind] - TRIAL_ORDER[b.kind]);
}

function trialDataset(group) {
  return {
    trialGroup: group.kind,
    trialHash: group.hash,
    trialKnown: group.known ? 'true' : 'false',
    trialTitle: group.title,
    ...(group.costModel ? {costModelVersion: group.costModel} : {}),
  };
}

function evidenceBlock(title, items, emptyReason, opposing) {
  const wrap = h('div', {});
  wrap.appendChild(h('p', {class: 'lbl', text: title}));
  if (Array.isArray(items) && items.length) {
    const list = h('ul', {class: 'why'});
    for (const item of items) {
      let text;
      if (item && typeof item === 'object') {
        if (item.summary !== null && item.summary !== undefined) text = String(item.summary);
        else if (item.layer !== null || item.observed_value !== null) {
          text = [item.layer, item.observed_value].filter((v) => v !== null && v !== undefined).map(String).join(': ');
        } else text = 'tidak ada';
      } else {
        text = item === null || item === undefined ? 'tidak ada' : String(item);
      }
      list.appendChild(h('li', {class: opposing ? 'no' : '', text}));
    }
    wrap.appendChild(list);
  } else {
    wrap.appendChild(h('p', {class: 'ai-note', text: `tidak ada karena ${reasonText(emptyReason)}.`}));
  }
  return wrap;
}

function buildCard(signal, trials) {
  const decision = signal && signal.decision ? signal.decision : {};
  const accounts = signal && Array.isArray(signal.accounts) ? signal.accounts : [];
  const candidate = decision.candidate && typeof decision.candidate === 'object' ? decision.candidate : null;
  const firstAccount = accounts[0] || null;
  const firstCard = parseCard(firstAccount);
  const promotion = decision.promotion_status || (firstCard && firstCard.identity ? firstCard.identity.promotion_status : null);
  const direction = decisionLabel(decision, candidate);

  const sig = h('div', {class: 'sig'});
  sig.appendChild(h('div', {class: 'top'},
    h('b', {text: decision.instrument ? String(decision.instrument) : (candidate && candidate.instrument ? String(candidate.instrument) : 'tidak ada')}),
    h('span', {class: `bg ${promotionClass(promotion)}`.trim(), text: promotionText(promotion)}),
    h('span', {class: `d ${direction === 'LONG' || direction === 'SHORT' ? direction : ''}`.trim(), text: direction})
  ));

  sig.appendChild(h('h2', {class: 'sec', text: 'Signal Card'}));
  const cardSummary = makeSummary();
  cardSummary.addPlain('Sinyal', decision.signal_id);
  cardSummary.addTime('Waktu sinyal', decision.decision_time);
  cardSummary.addPlain('Instrumen', decision.instrument || (firstCard && firstCard.instrument ? firstCard.instrument.canonical_instrument : null));
  cardSummary.addPlain('Market class', firstCard && firstCard.instrument ? firstCard.instrument.market_class : null);
  cardSummary.addPlain('Venue', firstCard && firstCard.instrument ? firstCard.instrument.venue : null);
  cardSummary.addPlain('Asal data', decision.data_origin ? originText(decision.data_origin) : null, 'asal data tidak dikirim engine');
  cardSummary.addPlain('Status promosi', promotion ? promotionText(promotion) : null, 'status promosi tidak dikirim engine');
  cardSummary.addPlain('Origin instrumen', decision.instrument_origin || (firstCard && firstCard.identity ? firstCard.identity.instrument_origin : null));
  const strategyText = [
    decision.strategy_id || (firstCard && firstCard.identity ? firstCard.identity.strategy_id : null),
    decision.strategy_version || (firstCard && firstCard.identity ? firstCard.identity.strategy_version : null),
  ].filter((v) => v !== null && v !== undefined && v !== '').join(' ');
  cardSummary.addPlain('Strategi', strategyText || null);
  cardSummary.addPlain('Engine', decision.engine_version || (firstCard && firstCard.identity ? firstCard.identity.engine_version : null));

  const cardFallback = firstCard ? 'field tidak dikirim engine' : 'signal_card_tidak_tersedia';
  if (candidate) {
    const entryLimit = candidate.entry_limit_price !== null && candidate.entry_limit_price !== undefined
      ? candidate.entry_limit_price
      : fieldValue(firstCard && firstCard.entry ? firstCard.entry.worst_entry_price : null);
    if (entryLimit !== null && entryLimit !== undefined) cardSummary.addText('Entry limit', String(entryLimit));
    else {
      cardSummary.addText('Entry limit', 'tidak ada');
      cardSummary.notes.push({label: 'Entry limit', reason: 'entry limit tidak dikirim engine'});
    }

    const zoneLow = candidate.entry_zone_low !== null && candidate.entry_zone_low !== undefined
      ? candidate.entry_zone_low
      : (firstCard && firstCard.entry && firstCard.entry.entry_zone && firstCard.entry.entry_zone.value ? firstCard.entry.entry_zone.value.low : null);
    const zoneHigh = candidate.entry_zone_high !== null && candidate.entry_zone_high !== undefined
      ? candidate.entry_zone_high
      : (firstCard && firstCard.entry && firstCard.entry.entry_zone && firstCard.entry.entry_zone.value ? firstCard.entry.entry_zone.value.high : null);
    if (zoneLow !== null && zoneLow !== undefined && zoneHigh !== null && zoneHigh !== undefined) {
      cardSummary.addText('Zona entry', `${zoneLow} s.d. ${zoneHigh}`);
    } else {
      cardSummary.addText('Zona entry', 'tidak ada');
      cardSummary.notes.push({label: 'Zona entry', reason: 'zona entry tidak dikirim engine'});
    }

    const entryMode = fieldValue(firstCard && firstCard.entry ? firstCard.entry.entry_mode : null);
    if (entryMode !== null) cardSummary.addText('Mode entry', entryMode);

    const stopLoss = candidate.stop_loss !== null && candidate.stop_loss !== undefined
      ? candidate.stop_loss
      : fieldValue(firstCard && firstCard.exit ? firstCard.exit.stop_loss : null);
    if (stopLoss !== null && stopLoss !== undefined) cardSummary.addText('Stop loss', String(stopLoss));
    else {
      cardSummary.addText('Stop loss', 'tidak ada');
      cardSummary.notes.push({label: 'Stop loss', reason: 'stop loss tidak dikirim engine'});
    }

    const expiry = candidate.expiry_utc || fieldValue(firstCard && firstCard.identity ? firstCard.identity.valid_until : null);
    if (expiry) cardSummary.addText('Expiry', formatTime(expiry));
    else {
      cardSummary.addText('Expiry', 'tidak ada');
      cardSummary.notes.push({label: 'Expiry', reason: 'expiry tidak dikirim engine'});
    }

    if (candidate.timeout_utc) cardSummary.addText('Timeout', formatTime(candidate.timeout_utc));
    else {
      cardSummary.addText('Timeout', 'tidak ada');
      cardSummary.notes.push({label: 'Timeout', reason: 'timeout tidak dikirim engine'});
    }
    cardSummary.addField('Timeout (detik)', firstCard && firstCard.exit ? firstCard.exit.timeout_seconds : null, {fallback: cardFallback});

    const invalidations = Array.isArray(candidate.invalidation_conditions) ? candidate.invalidation_conditions : null;
    if (invalidations && invalidations.length) cardSummary.addText('Invalidasi', invalidations.map((v) => String(v)).join(', '));
    else {
      cardSummary.addText('Invalidasi', 'tidak ada');
      cardSummary.notes.push({label: 'Invalidasi', reason: 'invalidasi tidak dikirim engine'});
    }

    if (candidate.exit_kind) cardSummary.addText('Exit kind', String(candidate.exit_kind));
    else {
      cardSummary.addText('Exit kind', 'tidak ada');
      cardSummary.notes.push({label: 'Exit kind', reason: 'exit kind tidak dikirim engine'});
    }

    const priorId = firstAccount && firstAccount.requires_closed_signal_id ? String(firstAccount.requires_closed_signal_id) : null;
    if (priorId) cardSummary.addText('Sinyal lama tutup dulu', priorId);
    else {
      cardSummary.addText('Sinyal lama tutup dulu', 'tidak ada');
      cardSummary.notes.push({
        label: 'Sinyal lama tutup dulu',
        reason: decision.prior_signal_exit_status === 'not_applicable'
          ? 'tidak ada sinyal lama yang harus selesai (prior_signal_exit_status=not_applicable)'
          : 'requires_closed_signal_id tidak dikirim engine',
      });
    }

    if (decision.prior_signal_exit_status) {
      if (decision.prior_signal_exit_status === 'not_applicable') {
        cardSummary.addText('Status sinyal lama', 'tidak ada');
        cardSummary.notes.push({label: 'Status sinyal lama', reason: 'tidak ada sinyal lama yang harus selesai (prior_signal_exit_status=not_applicable)'});
      } else {
        cardSummary.addText('Status sinyal lama', String(decision.prior_signal_exit_status));
      }
    } else {
      cardSummary.addText('Status sinyal lama', 'tidak ada');
      cardSummary.notes.push({label: 'Status sinyal lama', reason: 'prior_signal_exit_status tidak dikirim engine'});
    }

    cardSummary.addField('Take profit', firstCard && firstCard.exit ? firstCard.exit.take_profit : null, {fallback: cardFallback});
    cardSummary.addField('Net RR', firstCard && firstCard.risk_and_cost ? firstCard.risk_and_cost.net_rr : null, {fallback: cardFallback});
    cardSummary.addField('Breakeven win rate', firstCard && firstCard.risk_and_cost ? firstCard.risk_and_cost.breakeven_winrate : null, {fallback: cardFallback});
    cardSummary.addField('Trailing atau partial', firstCard && firstCard.exit ? firstCard.exit.trailing_or_partial : null, {fallback: cardFallback});
    cardSummary.addField('Substitusi exit', firstCard && firstCard.risk_and_cost ? firstCard.risk_and_cost.signal_reversal_substitute : null, {fallback: cardFallback});
  } else {
    const abstainFields = ['Entry limit', 'Zona entry', 'Stop loss', 'Expiry', 'Timeout', 'Invalidasi', 'Sinyal lama tutup dulu', 'Take profit', 'Net RR'];
    for (const label of abstainFields) cardSummary.addText(label, 'tidak ada');
    cardSummary.notes.push({
      label: abstainFields.join(', '),
      reason: 'keputusan ABSTAIN tidak membuat kandidat sinyal',
    });
  }
  sig.appendChild(cardSummary.summary);
  appendNotes(sig, cardSummary.notes);

  sig.appendChild(h('h2', {class: 'sec', text: 'Research'}));
  const researchSummary = makeSummary();
  // Label peran di kartu
  const cardRoleLabel = activationRoleLabel(decision.activation_role);
  if (cardRoleLabel !== null) {
    researchSummary.addText('Peran', cardRoleLabel);
  }
  researchSummary.addPlain('Keputusan riset', decision.decision);
  if (decision.decision && String(decision.decision).startsWith('ABSTAIN')) {
    if (decision.reason) {
      researchSummary.addText('Alasan', reasonText(decision.reason));
    } else {
      researchSummary.addText('Alasan', 'tidak ada');
      researchSummary.notes.push({label: 'Alasan', reason: 'alasan abstain tidak dikirim engine'});
    }
    // Kode alasan mentah selalu ada di kartu detail
    if (decision.reason) {
      researchSummary.addText('Kode alasan', String(decision.reason));
    }
  } else if (decision.reason) {
    researchSummary.addText('Alasan', reasonText(decision.reason));
    researchSummary.addText('Kode alasan', String(decision.reason));
  }
  researchSummary.addPlain('Arah sebelum', decision.direction_before);
  researchSummary.addPlain('Arah sesudah', decision.direction_after);
  researchSummary.addField('Forecast', decision.forecast);
  researchSummary.addPlain('Bar tersedia', decision.eligible_bar_count);
  sig.appendChild(researchSummary.summary);
  appendNotes(sig, researchSummary.notes);

  const supporting = Array.isArray(decision.supporting_evidence) ? decision.supporting_evidence : [];
  const opposing = Array.isArray(decision.opposing_evidence) ? decision.opposing_evidence : [];
  const supportingReason = firstCard && firstCard.rationale && firstCard.rationale.supporting_evidence
    ? firstCard.rationale.supporting_evidence.reason || 'no_supporting_evidence_recorded'
    : 'no_supporting_evidence_recorded';
  const opposingReason = firstCard && firstCard.rationale && firstCard.rationale.opposing_evidence
    ? firstCard.rationale.opposing_evidence.reason || 'no_opposing_evidence_recorded'
    : 'no_opposing_evidence_recorded';
  sig.appendChild(evidenceBlock('Bukti pendukung', supporting, supportingReason, false));
  sig.appendChild(evidenceBlock('Bukti penentang', opposing, opposingReason, true));

  sig.appendChild(h('h2', {class: 'sec', text: 'Event'}));
  const eventSummary = makeSummary();
  if (decision.event_status) eventSummary.addNode('Event', statusTag(decision.event_status));
  else {
    eventSummary.addText('Event', 'tidak ada');
    eventSummary.notes.push({label: 'Event', reason: 'event_status tidak dikirim engine'});
  }
  const eventReasons = firstCard && firstCard.decision ? firstCard.decision.event_reasons : null;
  if (Array.isArray(eventReasons) && eventReasons.length) {
    eventSummary.addText('Alasan event', eventReasons.map((v) => String(v)).join('; '));
  } else if (Array.isArray(eventReasons)) {
    eventSummary.addText('Alasan event', 'tidak ada');
    eventSummary.notes.push({label: 'Alasan event', reason: 'event_reasons kosong'});
  } else {
    eventSummary.addText('Alasan event', 'tidak ada');
    eventSummary.notes.push({
      label: 'Alasan event',
      reason: accounts.length ? 'event_reasons tidak dikirim engine' : 'keputusan ABSTAIN tidak menyertakan Signal Card',
    });
  }
  sig.appendChild(eventSummary.summary);
  appendNotes(sig, eventSummary.notes);

  sig.appendChild(h('h2', {class: 'sec', text: 'Risk per akun'}));
  if (!accounts.length) {
    sig.appendChild(h('p', {class: 'ai-note', text: noAssessmentText(decision, 'tidak ada: keputusan ini tidak memiliki penilaian akun.')}));
  } else {
    for (const group of groupAccountsByTrial(accounts, trials)) {
      const groupWrap = h('div', {dataset: trialDataset(group)});
      groupWrap.appendChild(h('h3', {class: 'lbl', text: group.title}));
      for (const account of group.accounts) {
        const accountCard = parseCard(account);
        const riskSummary = makeSummary();
        riskSummary.summary.dataset.assessment = 'true';
        riskSummary.summary.dataset.accountId = account.account_id !== null && account.account_id !== undefined ? String(account.account_id) : '';
        riskSummary.summary.dataset.riskDecision = account.decision !== null && account.decision !== undefined ? String(account.decision) : '';
        riskSummary.summary.dataset.trialKind = group.kind;
        riskSummary.summary.dataset.trialHash = group.hash;
        riskSummary.summary.dataset.trialKnown = group.known ? 'true' : 'false';
        riskSummary.addPlain('Akun', account.account_id);
        riskSummary.addPlain('Mata uang akun', account.account_currency);
        if (account.decision) riskSummary.addNode('Keputusan risiko', statusTag(account.decision));
        else {
          riskSummary.addText('Keputusan risiko', 'tidak ada');
          riskSummary.notes.push({label: 'Keputusan risiko', reason: 'decision tidak dikirim engine'});
        }
        riskSummary.addField('Lot', account.lot_size, {fallback: cardFallback});
        riskSummary.addField('Margin', account.margin_required, {fallback: cardFallback});
        riskSummary.addField('Risiko rencana', account.planned_risk, {fallback: cardFallback});
        riskSummary.addField('Risiko stres', account.stressed_risk, {fallback: cardFallback});
        riskSummary.addField('Spread', account.spread_cost, {fallback: cardFallback});
        riskSummary.addField('Komisi', account.commission_cost, {fallback: cardFallback});
        riskSummary.addField('Swap', account.swap_cost, {fallback: cardFallback});
        riskSummary.addField('Slippage', account.slippage_cost, {fallback: cardFallback});
        riskSummary.addField('Total biaya', account.total_cost, {fallback: cardFallback});
        riskSummary.addField('Biaya entry', accountCard && accountCard.risk_and_cost ? accountCard.risk_and_cost.entry_cost_total : null, {fallback: cardFallback});
        riskSummary.addField('Biaya exit saat SL', accountCard && accountCard.risk_and_cost ? accountCard.risk_and_cost.exit_cost_at_sl_total : null, {fallback: cardFallback});
        groupWrap.appendChild(riskSummary.summary);
        appendNotes(groupWrap, riskSummary.notes);

        const reasons = Array.isArray(account.reasons) ? account.reasons : [];
        if (reasons.length) {
          for (const reason of reasons) {
            groupWrap.appendChild(h('p', {
              class: account.decision === 'REJECT' ? 'ai-warn' : 'ai-note',
              text: reason === null || reason === undefined ? 'tidak ada' : String(reason),
            }));
          }
        } else {
          groupWrap.appendChild(h('p', {class: 'ai-note', text: 'tidak ada: alasan risiko tidak disertakan.'}));
        }
      }
      sig.appendChild(groupWrap);
    }
  }

  return h('section', {
    class: 'box',
    id: 'sigCard',
    dataset: {signalId: decision.signal_id !== null && decision.signal_id !== undefined ? String(decision.signal_id) : ''},
  }, sig);
}

function signalKey(signal, index) {
  if (signal && signal.decision && signal.decision.signal_id !== null && signal.decision.signal_id !== undefined && signal.decision.signal_id !== '') {
    return String(signal.decision.signal_id);
  }
  // Fallback stabil: decision_time + instrument (tidak bergantung urutan array)
  const dec = signal && signal.decision ? signal.decision : {};
  const t = dec.decision_time ? String(dec.decision_time) : '';
  const instr = dec.instrument ? String(dec.instrument) : '';
  if (t || instr) return `row-${t}-${instr}`;
  return `row-${index}`;
}

function defaultSelection(signals) {
  const withAccounts = signals.findIndex((signal) => signal && Array.isArray(signal.accounts) && signal.accounts.length > 0);
  const index = withAccounts >= 0 ? withAccounts : 0;
  return signals.length ? signalKey(signals[index], index) : null;
}

function buildList(signals, currentKey, trials) {
  const box = h('section', {class: 'box tw'});

  // Urutan: waktu terbaru dulu, lalu simbol A–Z
  const sorted = sortSignals(signals);

  // Peringatan putar ulang: satu baris di atas tabel bila ada baris pre_activation_replay
  const hasReplay = sorted.some((s) => s && s.decision && s.decision.activation_role === 'pre_activation_replay');
  if (hasReplay) {
    box.appendChild(h('p', {
      class: 'ai-note replay-notice',
      text: 'Keputusan putar ulang dihitung sesudah kejadian dan bukan hasil resmi.',
    }));
  }

  const table = h('table', {class: 'tbl'});
  const head = h('thead', {}, h('tr', {},
    h('th', {scope: 'col', class: 'hm', text: '#'}),
    h('th', {scope: 'col', class: 'hm', text: `Tanggal (${tzMode === 'utc' ? 'UTC' : 'lokal'})`}),
    h('th', {scope: 'col', text: 'Symbol'}),
    h('th', {scope: 'col', text: 'Decision'}),
    h('th', {scope: 'col', text: 'Event'}),
    h('th', {scope: 'col', text: 'Risk per akun'})
  ));
  const body = h('tbody');
  sorted.forEach((signal, index) => {
    const decision = signal && signal.decision ? signal.decision : {};
    const accounts = signal && Array.isArray(signal.accounts) ? signal.accounts : [];
    const candidate = decision.candidate && typeof decision.candidate === 'object' ? decision.candidate : null;
    const key = signalKey(signal, index);
    const direction = decisionLabel(decision, candidate);
    const dateText = decision.decision_time ? formatTime(decision.decision_time) : 'tidak ada';
    const instrument = decision.instrument ? String(decision.instrument) : 'tidak ada';
    const roleLabel = activationRoleLabel(decision.activation_role);

    // Tren dari direction_after (bukan direction label keputusan)
    const trendDir = decision.direction_after ? String(decision.direction_after) : null;
    const fcVal = decision.forecast && (decision.forecast.status === 'known' || decision.forecast.status === 'available') && decision.forecast.value !== null && decision.forecast.value !== undefined
      ? String(decision.forecast.value)
      : null;
    const fcNum = fcVal !== null ? parseFloat(fcVal) : null;
    const fcFormatted = fcNum !== null && !Number.isNaN(fcNum)
      ? fcNum.toLocaleString('id-ID', {minimumFractionDigits: 1, maximumFractionDigits: 1})
      : fcVal;
    let trendText;
    if (trendDir) {
      const trendWord = trendDir === 'LONG' ? 'naik' : trendDir === 'SHORT' ? 'turun' : trendDir.toLowerCase();
      trendText = fcFormatted !== null ? `Tren: ${trendWord} · forecast ${fcFormatted}` : `Tren: ${trendWord}`;
    } else {
      trendText = fcFormatted !== null ? `Tren: tidak ada · forecast ${fcFormatted}` : 'Tren: tidak ada';
    }

    const decisionCell = h('td', {class: 'txt dec'});
    // ABSTAIN tidak boleh pakai kelas up/down — class selalu 'muted'
    const isAbstain = direction === 'ABSTAIN';
    decisionCell.appendChild(h('b', {class: isAbstain ? 'muted' : decisionClass(direction), text: direction}));
    // Tren di bawah label keputusan, kelas terpisah dari sinyal
    decisionCell.appendChild(h('div', {class: 'tren muted', text: trendText}));
    if (decision.reason) {
      const code = String(decision.reason);
      const text = REASON_TEXT[code];
      const line = h('div', {class: 'muted', text: text || code});
      if (text) line.appendChild(h('span', {class: 'reason-code', text: ` (${code})`}));
      decisionCell.appendChild(line);
    }
    // Label peran (PUTAR ULANG / RESMI)
    if (roleLabel) {
      decisionCell.appendChild(h('div', {class: 'role-badge', text: roleLabel}));
    }

    const instrumentButton = h('button', {
      class: 'lnk',
      type: 'button',
      dataset: {pick: key},
      attrs: {'aria-label': `Pilih sinyal ${instrument} ${dateText}`},
      text: instrument,
    });

    const eventCell = h('td', {}, decision.event_status ? statusTag(decision.event_status) : h('span', {class: 'muted', text: 'tidak ada'}));

    const riskCell = h('td', {class: 'txt'});
    if (accounts.length) {
      for (const group of groupAccountsByTrial(accounts, trials)) {
        const groupWrap = h('div', {dataset: trialDataset(group)});
        groupWrap.appendChild(h('div', {class: 'lbl', text: group.title}));
        for (const account of group.accounts) {
          const line = h('div', {});
          line.appendChild(h('span', {class: 'muted', text: account && account.account_id ? String(account.account_id) : 'akun tidak ada'}));
          line.appendChild(document.createTextNode(' '));
          line.appendChild(account && account.decision ? statusTag(account.decision) : h('span', {class: 'muted', text: 'tidak ada'}));
          groupWrap.appendChild(line);
        }
        riskCell.appendChild(groupWrap);
      }
    } else {
      riskCell.classList.add('none');
      riskCell.appendChild(h('span', {class: 'muted', text: noAssessmentText(decision, 'tidak ada · tidak ada penilaian akun')}));
    }

    const symbolCell = h('td', {}, instrumentButton, h('div', {class: 'sm muted', text: dateText}));
    const row = h('tr', {
      dataset: {pick: key},
      class: key === currentKey ? 'on' : '',
    },
      h('td', {class: 'hm', text: String(index + 1)}),
      h('td', {class: 'hm', text: dateText}),
      symbolCell,
      decisionCell,
      eventCell,
      riskCell
    );
    body.appendChild(row);
  });
  table.appendChild(head);
  table.appendChild(body);
  box.appendChild(table);
  return box;
}

function retryButton() {
  return h('button', {
    class: 'act',
    type: 'button',
    text: 'Coba lagi',
    on: {click: () => load()},
  });
}

function setMode(text) {
  modeEl.textContent = text;
}

function updateHeader(data, opts = {}) {
  const base = 'Keputusan EWMAC dan penilaian risiko per akun';
  let subtitle = base;
  if (data && data.generated_at) {
    if (opts.disconnected) subtitle = `Engine terputus · Data terakhir ${formatTime(data.generated_at)} · ${tzLabel()}`;
    else subtitle = `${base} · Data dibuat ${formatTime(data.generated_at)} · ${tzLabel()}`;
  } else if (opts.disconnected) {
    subtitle = `Engine terputus · Belum ada data terakhir · ${tzLabel()}`;
  } else if (state === 'failed') {
    subtitle = 'Gagal memuat keputusan sinyal';
  } else if (state === 'loading') {
    subtitle = 'Menyiapkan keputusan EWMAC dan penilaian risiko per akun';
  } else if (state === 'empty') {
    subtitle = `Belum ada keputusan sinyal · ${tzLabel()}`;
  }
  ovS.textContent = subtitle;
  originLabel.textContent = data ? `Asal data: ${originTextForData(data)}` : 'Asal data: belum ada';

  const signals = data && Array.isArray(data.signals) ? data.signals : [];
  let selected = null;
  if (signals.length) {
    const sorted = sortSignals(signals);
    const index = sorted.findIndex((signal, i) => signalKey(signal, i) === selectedKey);
    selected = index >= 0 ? sorted[index] : sorted[0];
  }
  symName.textContent = selected && selected.decision && selected.decision.instrument ? String(selected.decision.instrument) : '-';
}

function paintContent(data, opts = {}) {
  const signals = Array.isArray(data.signals) ? data.signals : [];
  if (!signals.length) {
    renderEmpty(data, opts);
    return;
  }
  const sorted = sortSignals(signals);
  const keys = sorted.map(signalKey);
  if (!selectedKey || !keys.includes(selectedKey)) selectedKey = defaultSelection(sorted);
  const selectedIndex = keys.indexOf(selectedKey);
  const selected = selectedIndex >= 0 ? sorted[selectedIndex] : sorted[0];

  const body = h('div', {class: 'ov-b'});
  if (opts.disconnected) body.appendChild(disconnectedBlock(true));
  const cols = h('div', {class: 'cols'});
  cols.appendChild(buildList(signals, selectedKey, data.trials));
  cols.appendChild(buildCard(selected, data.trials));
  body.appendChild(cols);
  ovBody.replaceChildren(body);
  ov.dataset.state = opts.disconnected ? 'disconnected' : 'content';
  state = opts.disconnected ? 'disconnected' : 'content';
  updateHeader(data, {disconnected: !!opts.disconnected});
  setMode(opts.disconnected ? 'OFFLINE' : 'DEMO');
}

function disconnectedBlock(hasData) {
  const frag = document.createDocumentFragment();
  let text;
  if (hasData && lastData && lastData.generated_at) {
    text = `Engine terputus. Data terakhir tetap ditampilkan dengan jamnya; data baru tidak bisa dimuat sampai tersambung. Data terakhir: ${formatTime(lastData.generated_at)}.`;
  } else if (hasData) {
    text = 'Engine terputus. Data terakhir tetap ditampilkan; data baru tidak bisa dimuat sampai tersambung.';
  } else {
    text = 'Engine terputus. Belum ada data terakhir yang bisa ditampilkan. Periksa sambungan ke engine lalu coba lagi.';
  }
  frag.appendChild(h('div', {class: 'msg err', attrs: {role: 'alert'}, text}));
  frag.appendChild(h('div', {}, retryButton()));
  return frag;
}

function renderLoading() {
  state = 'loading';
  ov.dataset.state = 'loading';
  setMode('DEMO');
  ovBody.replaceChildren(h('div', {class: 'ov-b'}, h('div', {
    class: 'empty',
    text: 'Menyiapkan keputusan EWMAC dan penilaian risiko per akun.',
  })));
  updateHeader(null);
}

function renderEmpty(data, opts = {}) {
  state = opts.disconnected ? 'disconnected' : 'empty';
  ov.dataset.state = state;
  setMode(opts.disconnected ? 'OFFLINE' : 'DEMO');
  const body = h('div', {class: 'ov-b'});
  if (opts.disconnected) body.appendChild(disconnectedBlock(!!data));
  body.appendChild(h('div', {
    class: 'empty',
    text: 'Engine belum mengirim keputusan sinyal. Tunggu putaran EWMAC berikutnya atau periksa koneksi engine.',
  }));
  ovBody.replaceChildren(body);
  updateHeader(data, {disconnected: !!opts.disconnected});
}

function renderFailed() {
  state = 'failed';
  ov.dataset.state = 'failed';
  setMode('DEMO');
  const body = h('div', {class: 'ov-b'});
  body.appendChild(h('div', {
    class: 'msg err',
    attrs: {role: 'alert'},
    text: 'Keputusan sinyal gagal dimuat. Layar tidak menampilkan data apa pun sampai berhasil dimuat ulang.',
  }));
  body.appendChild(h('div', {}, retryButton()));
  ovBody.replaceChildren(body);
  updateHeader(null);
}

function renderDisconnected() {
  state = 'disconnected';
  ov.dataset.state = 'disconnected';
  setMode('OFFLINE');
  if (lastData && Array.isArray(lastData.signals) && lastData.signals.length) {
    paintContent(lastData, {disconnected: true});
    return;
  }
  const body = h('div', {class: 'ov-b'});
  body.appendChild(disconnectedBlock(false));
  if (lastData && Array.isArray(lastData.signals)) {
    body.appendChild(h('div', {
      class: 'empty',
      text: 'Engine belum mengirim keputusan sinyal. Tunggu putaran EWMAC berikutnya setelah tersambung.',
    }));
  }
  ovBody.replaceChildren(body);
  updateHeader(lastData, {disconnected: true});
}

async function load() {
  const seq = ++requestSeq;
  renderLoading();
  try {
    const response = await fetch('/v1/signals', {
      headers: {Accept: 'application/json'},
      cache: 'no-store',
    });
    if (seq !== requestSeq) return;
    if (!response.ok) {
      const error = new Error('http');
      error.kind = 'failed';
      throw error;
    }
    let data;
    try {
      data = await response.json();
    } catch {
      const error = new Error('parse');
      error.kind = 'failed';
      throw error;
    }
    if (seq !== requestSeq) return;
    if (!data || typeof data !== 'object' || !Array.isArray(data.signals)) {
      const error = new Error('shape');
      error.kind = 'failed';
      throw error;
    }
    if (!data.signals.every((signal) => signal && typeof signal === 'object' && signal.decision && typeof signal.decision === 'object')) {
      const error = new Error('shape');
      error.kind = 'failed';
      throw error;
    }
    lastData = data;
    lastDataAt = data.generated_at || null;
    if (!data.signals.length) renderEmpty(data);
    else paintContent(data);
  } catch (error) {
    if (seq !== requestSeq) return;
    if (error && error.kind === 'failed') renderFailed();
    else renderDisconnected();
  }
}

function selectSignal(key) {
  if (!lastData || !Array.isArray(lastData.signals)) return;
  const sorted = sortSignals(lastData.signals);
  const keys = sorted.map(signalKey);
  const index = keys.indexOf(key);
  if (index < 0) return;
  selectedKey = key;
  for (const row of ovBody.querySelectorAll('tr[data-pick]')) {
    row.classList.toggle('on', row.dataset.pick === key);
  }
  const host = ovBody.querySelector('#sigCard');
  if (host) host.replaceWith(buildCard(sorted[index], lastData.trials));
  updateHeader(lastData, {disconnected: state === 'disconnected'});
}

function setTz(mode) {
  if (mode !== 'local' && mode !== 'utc') return;
  tzMode = mode;
  for (const button of tzButtons) {
    const active = button.dataset.tz === tzMode;
    button.classList.toggle('on', active);
    button.setAttribute('aria-pressed', active ? 'true' : 'false');
  }
  if (lastData && Array.isArray(lastData.signals) && lastData.signals.length) {
    paintContent(lastData, {disconnected: state === 'disconnected'});
  } else if (lastData && state === 'empty') {
    renderEmpty(lastData);
  } else if (state === 'disconnected') {
    renderDisconnected();
  } else {
    updateHeader(lastData, {disconnected: state === 'disconnected'});
  }
}

tzGroup.addEventListener('click', (event) => {
  const button = event.target.closest('button[data-tz]');
  if (button) setTz(button.dataset.tz);
});

ovBody.addEventListener('click', (event) => {
  const pick = event.target.closest('[data-pick]');
  if (!pick) return;
  selectSignal(pick.dataset.pick);
});

document.getElementById('navSignals').addEventListener('click', () => {
  ov.scrollTo({top: 0, behavior: 'auto'});
});

window.addEventListener('offline', () => {
  requestSeq++;
  renderDisconnected();
});

window.addEventListener('online', () => {
  if (state === 'disconnected') load();
});

load();

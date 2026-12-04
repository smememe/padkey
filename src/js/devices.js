// Pure logic: which device instance and which control a MIDI message belongs to.
// No DOM and no Tauri here, so it can be tested with plain Node.

/** @typedef {{id:string, layout:string, name:string, shift:number, channel:number|null}} Instance */

export const DEFAULT_INSTANCES = Object.freeze([
  { id: 'fm1', layout: 'fm1', name: 'FM-1', shift: 0, channel: null },
  { id: 'smc-1', layout: 'smc-pad-pocket', name: 'SMC-PAD Pocket 1', shift: 0, channel: null },
]);

function matchesPortExact(lowerName, exact) {
  const target = exact.toLowerCase();
  if (lowerName === target) return true;
  if (lowerName.endsWith(target)) {
    const prefix = lowerName.slice(0, lowerName.length - target.length);
    return /^\d+- $/.test(prefix);
  }
  return false;
}

export function portMatches(layout, portName) {
  const name = portName.toLowerCase();
  return name.includes(layout.match.port.toLowerCase())
    || (layout.match.portExact ?? []).some(p => matchesPortExact(name, p));
}

/** Notes of a control after the instance's shift: [{note, dir}] (dir is 'cw'/'ccw' for knobs). */
export function controlNotes(control, shift) {
  if (control.inactive) return [];
  if (control.kind === 'knob') {
    return [{ note: control.noteCw + shift, dir: 'cw' }, { note: control.noteCcw + shift, dir: 'ccw' }];
  }
  return [{ note: control.note + shift, dir: null }];
}

/** Builds a lookup: instanceId -> Map(note -> {control, dir}). */
export function buildIndex(instances, layouts) {
  const index = new Map();
  for (const inst of instances) {
    const layout = layouts[inst.layout];
    if (!layout) continue;
    const byNote = new Map();
    for (const control of layout.controls) {
      for (const { note, dir } of controlNotes(control, inst.shift)) byNote.set(note, { control, dir });
    }
    index.set(inst.id, byNote);
  }
  return index;
}

/**
 * Finds the instance and control for a note message.
 * @returns {{instance: Instance, control: object, dir: string|null} | {unmatchedLayout: object} | null}
 *   unmatchedLayout: the port belongs to a known model but no instance has this note
 *   (e.g. a second unit set to other notes). null: the port is not a known model.
 */
export function matchNote(instances, layouts, index, portName, channel, note) {
  let knownModel = null;
  for (const inst of instances) {
    const layout = layouts[inst.layout];
    if (!layout || !portMatches(layout, portName)) continue;
    knownModel = layout;
    const wantChannel = inst.channel ?? layout.match.channel;
    if (wantChannel != null && wantChannel !== channel) continue;
    const hit = index.get(inst.id)?.get(note);
    if (hit) return { instance: inst, control: hit.control, dir: hit.dir };
  }
  if (!knownModel) {
    knownModel = Object.values(layouts).find(l => portMatches(l, portName)) ?? null;
  }
  return knownModel ? { unmatchedLayout: knownModel } : null;
}

/** The first control of a layout that sends a note (Pad 1 for the SMC-PAD): used when learning a unit. */
export function firstNote(layout) {
  const c = layout.controls.find(c => !c.inactive && c.kind !== 'knob');
  return c ? c.note : null;
}

/** A new instance for another unit of the same model, learned from the note its first control sent. */
export function learnInstance(instances, layout, channel, note) {
  const base = firstNote(layout);
  if (base == null) throw new Error(layout.name + ' has no control to learn from');
  const count = instances.filter(i => i.layout === layout.id).length;
  return {
    id: layout.id + '-' + Date.now().toString(36),
    layout: layout.id,
    name: layout.name + ' ' + (count + 1),
    shift: note - base,
    channel: channel === layout.match.channel ? null : channel,
  };
}

/** How many ports of each layout are present, to show which instances are connected. */
export function connectedInstances(instances, layouts, ports) {
  const out = new Set();
  const seen = {};
  for (const inst of instances) {
    const layout = layouts[inst.layout];
    if (!layout) continue;
    const portsOfModel = ports.filter(p => portMatches(layout, p.name)).length;
    seen[inst.layout] = (seen[inst.layout] ?? 0) + 1;
    if (seen[inst.layout] <= portsOfModel) out.add(inst.id);
  }
  return out;
}

/** Order in which devices are shown first: FM-1 before SMC-PAD (本人 11-22). */
export const LAYOUT_PRIORITY = Object.freeze(['fm1', 'smc-pad-pocket']);

/**
 * The device to show when the user has not picked one: the first connected one by
 * LAYOUT_PRIORITY (then by list order); if none is connected, the first device in that order.
 */
export function pickDefaultInstance(instances, connectedIds) {
  const rank = inst => {
    const p = LAYOUT_PRIORITY.indexOf(inst.layout);
    return p < 0 ? LAYOUT_PRIORITY.length : p;
  };
  const ordered = instances
    .map((inst, i) => ({ inst, i }))
    .sort((a, b) => rank(a.inst) - rank(b.inst) || a.i - b.i)
    .map(x => x.inst);
  return ordered.find(i => connectedIds.has(i.id)) ?? ordered[0] ?? null;
}

/**
 * Decides whether to re-open the accessibility permission modal when an action fires or is tried.
 * Returns { show: boolean, reminded: boolean } so it can be re-shown at most once per launch after
 * the user dismissed it with "あとで".
 */
export function shouldRemindPermission({ trusted, modalOpen, dismissed, reminded }) {
  if (trusted || modalOpen || !dismissed || reminded) {
    return { show: false, reminded: !!reminded };
  }
  return { show: true, reminded: true };
}

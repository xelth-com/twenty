// The scenes of the write-effects oracle (WP-073): what the reference does around a written record. `write-effects.mjs` runs
// them, against the reference alone (the recording) or against the reference and our gateway (the twin).
//
// A scene is a life of a few records of its own: a list of steps, each one or more mutations sent one after the other, after
// which everything that points at the scene's records is read back. A record is named by a label; `{ $id: label }` in a value
// becomes the id the label has on the side that is asked. Every create names its position, so no scene depends on another.
import { writableKeys, textOf, upperFirst } from './twin-cases.mjs';

export const ref = (label) => ({ $id: label });
export const MARK = 'wp073';
const TIPTAP = (text) => JSON.stringify({ type: 'doc', attrs: { schemaVersion: 1 }, content: [{ type: 'paragraph', content: [{ type: 'text', text }] }] });

/** The mutations of one object, by kind: `op(object, kind, variables, caller)`. */
export const makeScenes = (lib, members) => {
  const scenes = [];
  const scene = (name, build) => {
    const steps = [];
    let n = 0;
    const position = () => 700000 + ++n;
    const naming = (object, text) => {
      const f = lib.fieldsOf(lib.object(object)).find((x) => ['name', 'title'].includes(x.name));
      if (!f) return {};
      return { [f.name]: f.type === 'FULL_NAME' ? { firstName: MARK, lastName: text } : `${MARK} ${text}` };
    };
    const op = (object, kind, variables, caller = 'key') => ({ object, kind, variables, caller });
    const s = {
      step: (label, ...ops) => steps.push({ name: label, ops: ops.flat(Infinity) }),
      op,
      create: (object, label, data = {}, caller) => op(object, 'createOne', { data: { id: ref(label), ...naming(object, label), position: position(), ...data } }, caller),
      createMany: (object, labels, data = {}, caller) => op(object, 'createMany', { data: labels.map((label) => ({ id: ref(label), ...naming(object, label), position: position(), ...data })) }, caller),
      link: (object, label, data, caller) => op(object, 'createOne', { data: { id: ref(label), position: position(), ...data } }, caller),
      update: (object, label, data, caller) => op(object, 'updateOne', { id: ref(label), data }, caller),
      del: (object, label, caller) => op(object, 'deleteOne', { id: ref(label) }, caller),
      restore: (object, label, caller) => op(object, 'restoreOne', { id: ref(label) }, caller),
      destroy: (object, label, caller) => op(object, 'destroyOne', { id: ref(label) }, caller),
      many: (object, kind, labels, data, caller) => op(object, kind, { filter: { id: { in: labels.map(ref) } }, ...(data ? { data } : {}) }, caller),
    };
    build(s);
    scenes.push({ name, steps });
  };
  const join = (object, target) => `target${upperFirst(target)}Id` && (object === 'noteTarget' || object === 'taskTarget' || object === 'attachment') ? `target${upperFirst(target)}Id` : null;

  // 1. an update of every field: a record per key, so each diff is seen alone; the second and third update of a record merge into
  // the activity of the first (ten minutes)
  for (const name of ['person', 'company', 'opportunity', 'note', 'task', 'eckProbe']) {
    const object = lib.object(name);
    if (!object) continue;
    const targets = new Map();
    const relationTargets = [];
    for (const f of lib.fieldsOf(object)) {
      if (f.type !== 'RELATION' || f.settings?.relationType !== 'MANY_TO_ONE') continue;
      const target = lib.byId.get(f.relation.targetObjectMetadata.id);
      if (target?.nameSingular === 'workspaceMember') targets.set(target.id, members);
      else if (target && ['company', 'person'].includes(target.nameSingular)) {
        targets.set(target.id, [ref(`t-${target.nameSingular}-1`), ref(`t-${target.nameSingular}-2`)]);
        if (!relationTargets.includes(target.nameSingular)) relationTargets.push(target.nameSingular);
      }
    }
    const keys = writableKeys(lib, object, targets).filter((k) => k.field.type !== 'RICH_TEXT');
    for (const f of lib.fieldsOf(object)) if (f.type === 'RICH_TEXT') keys.push({ key: f.name, values: [{ tiptap: TIPTAP('first') }, { tiptap: TIPTAP('second') }] });
    const L = (k) => `${name}-${k.key}`;
    scene(`fields-${name}`, (s) => {
      if (relationTargets.length) s.step('the targets', relationTargets.map((t) => [s.create(t, `t-${t}-1`), s.create(t, `t-${t}-2`)]));
      s.step('create', s.createMany(name, keys.map(L)));
      s.step('update to a value', keys.map((k) => s.update(name, L(k), { [k.key]: k.values[0] })));
      s.step('update to the same value', keys.map((k) => s.update(name, L(k), { [k.key]: k.values[0] })));
      s.step('update to another value', keys.map((k) => s.update(name, L(k), { [k.key]: k.values[1] })));
      s.step('update to null', keys.filter((k) => k.field?.isNullable !== false).map((k) => s.update(name, L(k), { [k.key]: null })));
      s.step('system fields', s.update(name, L(keys[0]), { position: 5 }), s.update(name, L(keys[1 % keys.length]), { createdBy: { source: 'IMPORT' } }),
        s.update(name, L(keys[2 % keys.length]), { updatedAt: '2025-03-04T05:06:07Z' }), s.update(name, L(keys[0]), {}));
      s.step('destroy', s.many(name, 'destroyMany', keys.map(L)));
    });
  }

  // 2. the life of a record with everything that can hang on it
  const LIFE = ['person', 'company', 'opportunity', 'eckProbe'];
  for (const name of LIFE) {
    scene(`life-${name}`, (s) => {
      const t = (object, target) => join(object, target);
      s.step('create', s.create(name, 'x'), s.create(name, 'y'));
      s.step('notes and tasks', s.create('note', 'note1'), s.create('note', 'note2'), s.create('task', 'task1'), s.create('task', 'task2'));
      s.step('targets', s.link('noteTarget', 'nt1', { noteId: ref('note1'), [t('noteTarget', name)]: ref('x') }), s.link('noteTarget', 'nt2', { noteId: ref('note2'), [t('noteTarget', name)]: ref('x') }),
        s.link('noteTarget', 'nt3', { noteId: ref('note2'), [t('noteTarget', name)]: ref('y') }), s.link('taskTarget', 'tt1', { taskId: ref('task1'), [t('taskTarget', name)]: ref('x') }));
      s.step('an attachment', s.link('attachment', 'at1', { name: 'wp073.txt', [t('attachment', name)]: ref('x') }));
      if (name === 'company') s.step('records that name it', s.create('person', 'p1', { companyId: ref('x') }), s.create('opportunity', 'o1', { companyId: ref('x') }), s.create('eckProbe', 'e1', { fRelationId: ref('x') }),
        s.create('eckProbe', 'e2', { fMorphRelationCompanyId: ref('x') }));
      if (name === 'person') s.step('records that name it', s.create('company', 'c1'), s.create('opportunity', 'o1', { pointOfContactId: ref('x') }), s.update('person', 'x', { companyId: ref('c1') }));
      if (name === 'opportunity') s.step('records it names', s.create('company', 'c1'), s.create('person', 'p1'), s.update('opportunity', 'x', { companyId: ref('c1'), pointOfContactId: ref('p1') }));
      s.step('soft delete', s.del(name, 'x'));
      s.step('soft delete again', s.del(name, 'x'));
      s.step('update of a deleted record', s.update(name, 'x', name === 'person' ? { jobTitle: 'gone' } : { name: 'gone' }));
      s.step('restore', s.restore(name, 'x'));
      s.step('restore again', s.restore(name, 'x'));
      s.step('soft delete before the destroy', s.del(name, 'x'));
      s.step('destroy', s.destroy(name, 'x'));
      s.step('destroy of a live record', s.destroy(name, 'y'));
      s.step('destroy the notes and tasks', s.many('note', 'destroyMany', ['note1', 'note2']), s.many('task', 'destroyMany', ['task1', 'task2']));
    });
  }

  // 3. a note and a task: what reaches the records they are linked to
  for (const [name, target, key] of [['note', 'noteTarget', 'noteId'], ['task', 'taskTarget', 'taskId']]) {
    const FOUR = ['person', 'company', 'opportunity', 'eckProbe'];
    scene(`life-${name}`, (s) => {
      s.step('the records', FOUR.map((o) => s.create(o, o)), s.create('company', 'other'));
      s.step('create', s.create(name, 'n'));
      s.step('targets', FOUR.map((o) => s.link(target, `t-${o}`, { [key]: ref('n'), [join(target, o)]: ref(o) })));
      s.step('an attachment', s.link('attachment', 'at', { name: 'wp073.txt', [join('attachment', name)]: ref('n') }));
      s.step('update of the title', s.update(name, 'n', { title: 'wp073 second title' }));
      s.step('another update of the title', s.update(name, 'n', { title: 'wp073 third title' }));
      s.step('update of the body', s.update(name, 'n', { bodyV2: { tiptap: TIPTAP('the body') } }));
      s.step('update of the title and the body', s.update(name, 'n', { title: 'wp073 fourth title', bodyV2: { tiptap: TIPTAP('the second body') } }));
      s.step('a target moved to another record', s.update(target, 't-company', { [join(target, 'company')]: ref('other') }));
      s.step('a target moved to another kind of record', s.update(target, 't-opportunity', { [join(target, 'opportunity')]: null, [join(target, 'company')]: ref('company') }));
      s.step('a target without its record', s.update(target, 't-eckProbe', { [join(target, 'eckProbe')]: null }));
      s.step('soft delete of a target', s.del(target, 't-person'));
      s.step('update of the title without that target', s.update(name, 'n', { title: 'wp073 fifth title' }));
      s.step('restore of the target', s.restore(target, 't-person'));
      s.step('soft delete of a target again', s.del(target, 't-person'));
      s.step('soft delete', s.del(name, 'n'));
      s.step('update of the title of a deleted one', s.update(name, 'n', { title: 'wp073 sixth title' }));
      s.step('restore', s.restore(name, 'n'));
      s.step('restore again', s.restore(name, 'n'));
      s.step('destroy of a target', s.destroy(target, 't-person'));
      s.step('soft delete before the destroy', s.del(name, 'n'));
      s.step('destroy', s.destroy(name, 'n'));
      s.step('destroy the records', FOUR.map((o) => s.destroy(o, o)), s.destroy('company', 'other'));
    });
    scene(`edges-${name}`, (s) => {
      s.step('the records', s.create('person', 'p'), s.create('company', 'c'), s.create(name, 'n1'), s.create(name, 'n2'), s.create(name, 'untitled', { title: null }));
      s.step('two targets in one batch', s.op(target, 'createMany', { data: [{ id: ref('a'), position: 1, [key]: ref('n1'), [join(target, 'person')]: ref('p') }, { id: ref('b'), position: 2, [key]: ref('n2'), [join(target, 'person')]: ref('p') }] }));
      s.step('one with two records', s.link(target, 'two', { [key]: ref('n1'), [join(target, 'person')]: ref('p'), [join(target, 'company')]: ref('c') }));
      s.step('one of an untitled one', s.link(target, 'un', { [key]: ref('untitled'), [join(target, 'company')]: ref('c') }));
      s.step('the same record twice', s.link(target, 'a2', { [key]: ref('n1'), [join(target, 'person')]: ref('p') }));
      s.step('title', s.update(name, 'n1', { title: 'wp073 changed' }));
      s.step('the other end moved', s.update(target, 'b', { [key]: ref('n1') }));
      s.step('two updates of titles', s.many(name, 'updateMany', ['n1', 'n2', 'untitled'], { title: 'wp073 all the same' }));
      s.step('the person deleted', s.del('person', 'p'));
      s.step('title, the person deleted', s.update(name, 'n1', { title: 'wp073 after the person' }));
      s.step('soft delete of many', s.many(name, 'deleteMany', ['n1', 'n2', 'untitled']));
      s.step('a target of a deleted one', s.link(target, 'late', { [key]: ref('n1'), [join(target, 'company')]: ref('c') }));
      s.step('restore of many', s.many(name, 'restoreMany', ['n1', 'n2', 'untitled']));
      s.step('destroy of many targets', s.many(target, 'destroyMany', ['a', 'a2']));
      s.step('destroy of many', s.many(name, 'destroyMany', ['n1', 'n2', 'untitled']));
      s.step('destroy the records', s.destroy('person', 'p'), s.destroy('company', 'c'));
    });
  }

  // 4. attachments
  scene('attachments', (s) => {
    s.step('the records', s.create('person', 'p'), s.create('company', 'c'), s.create('note', 'n'), s.create('task', 't'), s.create('opportunity', 'o'), s.create('eckProbe', 'e'));
    s.step('create', s.link('attachment', 'a', { name: 'a.txt', targetPersonId: ref('p') }), s.link('attachment', 'an', { name: 'n.txt', targetNoteId: ref('n') }), s.link('attachment', 'ae', { name: 'e.txt', targetEckProbeId: ref('e') }));
    s.step('create for an opportunity and a task', s.link('attachment', 'ao', { name: 'o.txt', targetOpportunityId: ref('o') }), s.link('attachment', 'at', { name: 't.txt', targetTaskId: ref('t') }));
    s.step('without a record', s.link('attachment', 'none', { name: 'none.txt' }));
    s.step('without a name', s.link('attachment', 'nameless', { targetPersonId: ref('p') }));
    s.step('rename', s.update('attachment', 'a', { name: 'b.txt' }));
    s.step('moved', s.update('attachment', 'a', { targetPersonId: null, targetCompanyId: ref('c') }));
    s.step('given a record', s.update('attachment', 'none', { targetCompanyId: ref('c') }));
    s.step('soft delete', s.del('attachment', 'a'));
    s.step('restore', s.restore('attachment', 'a'));
    s.step('destroy of a live one', s.destroy('attachment', 'a'));
    s.step('soft delete of its record', s.del('person', 'p'));
    s.step('destroy of the records', s.destroy('person', 'p'), s.destroy('company', 'c'), s.destroy('note', 'n'), s.destroy('task', 't'), s.destroy('opportunity', 'o'), s.destroy('eckProbe', 'e'));
  });

  // 5. the many forms, on records with links
  for (const name of ['person', 'company', 'opportunity', 'eckProbe']) {
    scene(`many-${name}`, (s) => {
      const text = name === 'person' ? (v) => ({ jobTitle: v }) : (v) => ({ name: v });
      const all = ['m1', 'm2', 'm3'];
      s.step('create', s.createMany(name, all));
      s.step('links', s.create('note', 'n'), s.op('noteTarget', 'createMany', { data: all.map((l, i) => ({ id: ref(`nt-${l}`), position: i, noteId: ref('n'), [join('noteTarget', name)]: ref(l) })) }));
      s.step('update', s.many(name, 'updateMany', all, text('wp073 many')));
      s.step('update that changes one', s.update(name, 'm1', text('wp073 other')), s.many(name, 'updateMany', all, text('wp073 many')));
      s.step('soft delete of two', s.many(name, 'deleteMany', ['m1', 'm2']));
      s.step('soft delete of all', s.many(name, 'deleteMany', all));
      s.step('update of deleted ones', s.many(name, 'updateMany', all, text('wp073 gone')));
      s.step('restore', s.many(name, 'restoreMany', ['m1', 'm2']));
      s.step('restore of all', s.many(name, 'restoreMany', all));
      s.step('destroy', s.many(name, 'destroyMany', ['m1', 'm2']));
      s.step('soft delete of the note', s.del('note', 'n'));
      s.step('destroy of the rest', s.destroy(name, 'm3'), s.destroy('note', 'n'));
    });
  }

  // 6. a member writes, and a key after a member (activities merge by author)
  scene('member', (s) => {
    const m = 'member';
    s.step('create', s.create('person', 'p', {}, m), s.create('company', 'c', {}, m), s.create('note', 'n', {}, m), s.create('task', 't', {}, m));
    s.step('link', s.link('noteTarget', 'nt', { noteId: ref('n'), targetPersonId: ref('p') }, m), s.link('taskTarget', 'tt', { taskId: ref('t'), targetCompanyId: ref('c') }, m));
    s.step('update', s.update('person', 'p', { jobTitle: 'by the member' }, m), s.update('note', 'n', { title: 'wp073 by the member' }, m));
    s.step('update by the key', s.update('person', 'p', { jobTitle: 'by the key' }), s.update('note', 'n', { title: 'wp073 by the key' }));
    s.step('update by the member again', s.update('person', 'p', { jobTitle: 'by the member again', companyId: ref('c') }, m), s.update('note', 'n', { title: 'wp073 by the member again' }, m));
    s.step('soft delete', s.del('person', 'p', m), s.del('note', 'n', m), s.del('task', 't', m));
    s.step('restore by the key', s.restore('person', 'p'), s.restore('note', 'n'), s.restore('task', 't'));
    s.step('destroy', s.destroy('person', 'p', m), s.destroy('note', 'n', m), s.destroy('task', 't', m), s.destroy('company', 'c', m));
  });

  // 7. repeated life inside ten minutes: which activities merge
  scene('merges', (s) => {
    s.step('create', s.create('company', 'c'), s.create('note', 'n'), s.create('company', 'd'));
    s.step('update', s.update('company', 'c', { tagline: 'one', employees: 1 }));
    s.step('update of one and of another', s.update('company', 'c', { tagline: 'two', visaSponsorship: true }));
    s.step('back to the first value', s.update('company', 'c', { tagline: '' }));
    s.step('delete', s.del('company', 'c'));
    s.step('restore', s.restore('company', 'c'));
    s.step('delete again', s.del('company', 'c'));
    s.step('restore again', s.restore('company', 'c'));
    s.step('link', s.link('noteTarget', 'x', { noteId: ref('n'), targetCompanyId: ref('c') }));
    s.step('unlink', s.destroy('noteTarget', 'x'));
    s.step('link again', s.link('noteTarget', 'x2', { noteId: ref('n'), targetCompanyId: ref('c') }));
    s.step('unlink by a soft delete', s.del('noteTarget', 'x2'));
    s.step('link once more', s.link('noteTarget', 'x3', { noteId: ref('n'), targetCompanyId: ref('c') }));
    s.step('unlink by another soft delete', s.del('noteTarget', 'x3'));
    s.step('soft delete of the note with only deleted targets', s.del('note', 'n'));
    s.step('restore of the note', s.restore('note', 'n'));
    s.step('destroy', s.destroy('company', 'c'), s.destroy('note', 'n'), s.destroy('company', 'd'));
  });

  return scenes;
};

export const textOfOp = (lib, op, selection) => textOf(lib.object(op.object), op.kind, selection);

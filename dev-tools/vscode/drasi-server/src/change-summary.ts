import { ConfigurationChange } from './models/common';

type ChangeRecord = Record<string, any>;

const VERBS: Record<string, string> = { added: 'Added', updated: 'Changed', deleted: 'Removed' };

/**
 * One line per component and connection a configuration change adds,
 * changes or removes, naming components by name. The resources DrasiLib
 * derives for them are counted, not listed.
 */
export function summarizeChange(change: ConfigurationChange, knownNames: Map<string, string> = new Map()): string[] {
  const names = new Map(knownNames);
  for (const operation of change.operations) {
    for (const record of [operation.record, operation.before, (operation as ChangeRecord).after]) {
      if (record?.record === 'component' && typeof record.id === 'string' && typeof record.name === 'string') {
        names.set(record.id, record.name);
      }
    }
  }
  const name = (id: unknown) => (typeof id === 'string' ? names.get(id) ?? id : String(id));
  const lines: string[] = [];
  const resources: Record<string, number> = {};
  for (const operation of change.operations) {
    const record: ChangeRecord | undefined = operation.record ?? (operation as ChangeRecord).after ?? operation.before;
    const verb = VERBS[operation.op] ?? operation.op;
    if (record?.record === 'component') {
      // A role is camelCase (`continuousModel`); show it as words.
      const role = typeof record.role === 'string' ? record.role.replace(/([a-z])([A-Z])/g, '$1 $2').toLowerCase() : 'component';
      lines.push(`${verb} ${role} ${record.name ?? record.id} (${record.kind})`);
    } else if (record?.record === 'connection') {
      const link = `${name(record.producer)}.${record.outputPort} → ${name(record.subscriber)}.${record.inputPort}`;
      lines.push(`${operation.op === 'added' ? 'Connected' : operation.op === 'deleted' ? 'Disconnected' : 'Changed connection'} ${link}`);
    } else {
      resources[verb] = (resources[verb] ?? 0) + 1;
    }
  }
  for (const [verb, count] of Object.entries(resources)) {
    lines.push(`${verb} ${count} derived resource${count === 1 ? '' : 's'}`);
  }
  return lines;
}

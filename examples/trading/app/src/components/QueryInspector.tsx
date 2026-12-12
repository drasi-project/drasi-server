// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at http://www.apache.org/licenses/LICENSE-2.0

import { useState } from 'react';
import { useDrasiClient, useDrasiQueryDefinition, useDrasiServerUiUrl } from '@drasi/react/react';
import type { QueryEntry } from '@drasi/react/client';
import { CodeViewerDialog } from './CodeViewerDialog';

/** Trading's displayed query definition entry; not part of table presentation. */
export function formatQueryEntry(entry: QueryEntry): string {
  const lines: string[] = [];
  const scalar = (value: unknown) =>
    typeof value === 'string' || typeof value === 'boolean' || typeof value === 'number'
      ? String(value) : JSON.stringify(value);
  const addField = (indent: string, label: string, value: unknown) => {
    if (value !== undefined && value !== null) lines.push(`${indent}${label}: ${scalar(value)}`);
  };
  addField('', 'name', entry.name);
  addField('', 'kind', entry.kind);
  addField('', 'version', entry.version);
  addField('', 'description', entry.description);
  if (entry.inputs?.length) {
    lines.push('inputs:');
    for (const input of entry.inputs) lines.push(`  - ${scalar(input)}`);
  }
  const { query, joins, ...settings } = entry.config;
  lines.push('config:', '  query: |');
  for (const line of query.trim().split('\n')) lines.push(`    ${line}`);
  if (Array.isArray(joins) && joins.length > 0) {
    lines.push('  joins:');
    for (const join of joins) {
      if (join === null || typeof join !== 'object' || Array.isArray(join)) {
        lines.push(`    - ${scalar(join)}`);
        continue;
      }
      lines.push(`    - id: ${scalar(join.id)}`);
      if (Array.isArray(join.keys) && join.keys.length > 0) {
        lines.push('      keys:');
        for (const key of join.keys) lines.push(`        - ${scalar(key)}`);
      }
    }
  }
  for (const [label, value] of Object.entries(settings)) addField('  ', label, value);
  return lines.join('\n');
}

interface QueryInspectorProps {
  queryId: string;
  title: string;
  codeSnippet: string;
  onClose: () => void;
}

function DefinitionAttempt(props: QueryInspectorProps & { onRetry: () => void }) {
  const { entry, loading, error } = useDrasiQueryDefinition(props.queryId);
  const { error: connectionError, retry: retryConnection } = useDrasiClient();
  const drasiUiUrl = useDrasiServerUiUrl();
  const sharedFailure = error !== null && error === connectionError;
  const definition = loading ? 'Loading query definition...'
    : error ? `Unable to load query definition: ${error.message}`
    : entry ? formatQueryEntry(entry) : 'Query not found';
  return (
    <CodeViewerDialog
      isOpen
      onClose={props.onClose}
      title={props.title}
      reactCode={props.codeSnippet}
      cypherQuery={definition}
      drasiUiUrl={drasiUiUrl}
      statusSlot={error && (
        <div role="alert">
          <button type="button" onClick={sharedFailure ? retryConnection : props.onRetry}>
            {sharedFailure ? 'Retry connection' : 'Retry query definition'}
          </button>
        </div>
      )}
    />
  );
}

/** Mount only while open. Local retries remount this read; shared failures use the provider retry. */
export function QueryInspector(props: QueryInspectorProps) {
  const [attempt, setAttempt] = useState(0);
  return <DefinitionAttempt {...props} key={attempt} onRetry={() => setAttempt(attempt + 1)} />;
}

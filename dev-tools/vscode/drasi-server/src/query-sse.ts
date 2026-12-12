/** The data of one SSE event (its `data:` lines joined); comments, ids and event names are ignored. */
export function sseData(chunk: string): string {
  const data: string[] = [];
  for (const line of chunk.split('\n')) {
    if (line.startsWith('data:')) {
      data.push(line.slice(5).replace(/^ /, ''));
    }
  }
  return data.join('\n');
}

export function processSseBuffer(buffer: string): { events: string[]; remaining: string } {
  const events: string[] = [];
  let remaining = buffer.replace(/\r\n/g, '\n');
  let boundary = remaining.indexOf('\n\n');
  while (boundary >= 0) {
    const chunk = remaining.slice(0, boundary).trim();
    remaining = remaining.slice(boundary + 2);
    if (chunk) {events.push(chunk);}
    boundary = remaining.indexOf('\n\n');
  }
  return { events, remaining };
}

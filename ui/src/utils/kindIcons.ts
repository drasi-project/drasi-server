import { Database, FileText, FlaskConical, Gauge, Globe, Radio, Rss, Zap } from "lucide-react";
import type { ElementType } from "react";

/** An icon for a kind, from the family its name names (`drasi.network/http-source` → HTTP). */
export function sourceIcon(kind: string): ElementType {
  if (/postgres|mysql|mssql|sqlite/.test(kind)) return Database;
  if (/http/.test(kind)) return Globe;
  if (/grpc/.test(kind)) return Radio;
  if (/mock/.test(kind)) return FlaskConical;
  return Database;
}

export function reactionIcon(kind: string): ElementType {
  if (/sse/.test(kind)) return Rss;
  if (/log/.test(kind)) return FileText;
  if (/http/.test(kind)) return Globe;
  if (/grpc/.test(kind)) return Radio;
  if (/profiler/.test(kind)) return Gauge;
  return Zap;
}

/** The short name of a kind, after its family: `drasi.network/http-source` → `http-source`. */
export function shortKind(kind: string): string {
  return kind.slice(kind.lastIndexOf("/") + 1);
}

export type SelectionKind = 'ip' | 'url' | 'path' | 'registry' | 'text';

export interface Detected {
  kind: SelectionKind;
  /** Cleaned value without surrounding whitespace or matching wrappers. */
  value: string;
  /** Short category name for the context menu header. */
  label: string;
  /** Ready-to-open sandbox URL when the selection is a URL or IP. */
  url?: string;
  /** Value for local table search. */
  search: string;
  /** Query for "Search all recordings". */
  query: string;
}

const REGISTRY = /^(HKLM|HKCU|HKCR|HKU|HKCC|HKEY_LOCAL_MACHINE|HKEY_CURRENT_USER|HKEY_CLASSES_ROOT|HKEY_USERS|HKEY_CURRENT_CONFIG)\\.+$/i;
const DRIVE_PATH = /^[a-zA-Z]:[\\/][^\r\n<>|*?"]*$/;
const UNC_PATH = /^\\\\[^\\\s<>|*?"]+\\[^\\\s<>|*?"]+[^\r\n<>|*?"]*$/;
const ENV_PATH = /^%[A-Za-z0-9_()]+%\\[^\r\n<>|*?"]+$/;

function unwrap(raw: string): string {
  let text = raw.trim().replace(/[,;]+$/, '').trim();
  const pairs: [string, string][] = [['"', '"'], ["'", "'"], ['`', '`'], ['(', ')'], ['<', '>'], ['{', '}']];
  for (let pass = 0; pass < 2; pass++) {
    for (const [open, close] of pairs) {
      if (text.length > 2 && text.startsWith(open) && text.endsWith(close)) text = text.slice(1, -1).trim();
    }
    if (text.length > 2 && text.startsWith('[') && text.endsWith(']') && !text.includes(']:')) text = text.slice(1, -1).trim();
    text = text.replace(/[,;]+$/, '').trim();
  }
  return text;
}

function isIpv4(text: string): boolean {
  const parts = text.split('.');
  if (parts.length !== 4) return false;
  return parts.every(part => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255);
}

function isIpv6(text: string): boolean {
  if (!text.includes(':') || !/^[0-9a-fA-F:]+$/.test(text)) return false;
  const halves = text.split('::');
  if (halves.length > 2) return false;
  const groups = halves.flatMap(half => half ? half.split(':') : []);
  if (groups.some(group => group.length === 0 || group.length > 4)) return false;
  return halves.length === 2 ? groups.length < 8 : groups.length === 8;
}

function parseIp(text: string): { host: string; port?: number } | null {
  if (/\s/.test(text)) return null;
  const bracket = /^\[([^\]]+)\]:(\d{1,5})$/.exec(text);
  if (bracket) {
    const port = Number(bracket[2]);
    return isIpv6(bracket[1]!) && port >= 1 && port <= 65535 ? { host: bracket[1]!, port } : null;
  }
  if (isIpv6(text)) return { host: text };
  const v4Port = /^([^:]+):(\d{1,5})$/.exec(text);
  if (v4Port) {
    const port = Number(v4Port[2]);
    return isIpv4(v4Port[1]!) && port >= 1 && port <= 65535 ? { host: v4Port[1]!, port } : null;
  }
  return isIpv4(text) ? { host: text } : null;
}

function quote(text: string): string {
  const clean = text.replaceAll('"', '').trim();
  return /[\s:|]/.test(clean) ? `"${clean}"` : clean;
}

/** Identifies whether selected text is a URL, IP address, file/registry path, or plain text. */
export function detectSelection(raw: string): Detected | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const single = !/[\r\n]/.test(trimmed);
  const value = single ? unwrap(trimmed) : trimmed;
  if (!value) return null;

  if (single && !/\s/.test(value)) {
    const candidate = value.replace(/[.,;]+$/, '');
    if (/^(https?|ftp):\/\/\S+$/i.test(candidate)) {
      try {
        const parsed = new URL(candidate);
        if (parsed.hostname) {
          const host = parsed.hostname.replace(/^\[|\]$/g, '');
          const isHttp = parsed.protocol === 'http:' || parsed.protocol === 'https:';
          return {
            kind: 'url',
            value: candidate,
            label: 'URL',
            url: isHttp ? candidate : undefined,
            search: candidate,
            query: isIpv4(host) || isIpv6(host) ? `ip:${host}` : `domain:${host}`,
          };
        }
      } catch { /* fall through */ }
    }
    const ip = parseIp(candidate);
    if (ip) {
      const scheme = ip.port === 443 ? 'https' : 'http';
      const formattedHost = ip.host.includes(':') ? `[${ip.host}]` : ip.host;
      const suffix = ip.port && !((scheme === 'http' && ip.port === 80) || (scheme === 'https' && ip.port === 443)) ? `:${ip.port}` : '';
      return {
        kind: 'ip',
        value: candidate,
        label: 'IP',
        url: `${scheme}://${formattedHost}${suffix}/`,
        search: ip.host,
        query: `ip:${ip.host}`,
      };
    }
  }

  if (single && REGISTRY.test(value)) {
    return { kind: 'registry', value, label: 'Registry', search: value, query: quote(value) };
  }

  if (single && (DRIVE_PATH.test(value) || UNC_PATH.test(value) || ENV_PATH.test(value))) {
    return { kind: 'path', value, label: 'Path', search: value, query: `path:${quote(value)}` };
  }

  const compact = trimmed.replace(/\s+/g, ' ');
  return { kind: 'text', value: trimmed, label: 'Text', search: compact, query: quote(compact) };
}

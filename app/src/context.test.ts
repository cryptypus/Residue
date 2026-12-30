import { expect, test } from 'vitest';
import { detectSelection } from './context';

test('detects IPv4, IPv6, and ports', () => {
  expect(detectSelection('192.168.1.1')).toMatchObject({ kind: 'ip', value: '192.168.1.1', url: 'http://192.168.1.1/', query: 'ip:192.168.1.1' });
  expect(detectSelection('1.1.1.1:443')).toMatchObject({ kind: 'ip', value: '1.1.1.1:443', url: 'https://1.1.1.1/', search: '1.1.1.1', query: 'ip:1.1.1.1' });
  expect(detectSelection('10.0.0.5:8080')).toMatchObject({ kind: 'ip', url: 'http://10.0.0.5:8080/', query: 'ip:10.0.0.5' });
  expect(detectSelection('2001:db8::1')).toMatchObject({ kind: 'ip', url: 'http://[2001:db8::1]/', query: 'ip:2001:db8::1' });
  expect(detectSelection('[::1]:8443')).toMatchObject({ kind: 'ip', url: 'http://[::1]:8443/', query: 'ip:::1' });
  expect(detectSelection('999.1.2.3')?.kind).toBe('text');
});

test('detects URLs and strips matching wrappers', () => {
  expect(detectSelection('"https://example.com/path?q=1"')).toMatchObject({ kind: 'url', value: 'https://example.com/path?q=1', url: 'https://example.com/path?q=1', query: 'domain:example.com' });
  expect(detectSelection('(http://192.168.1.5:8080/test),')).toMatchObject({ kind: 'url', value: 'http://192.168.1.5:8080/test', url: 'http://192.168.1.5:8080/test', query: 'ip:192.168.1.5' });
  expect(detectSelection('ftp://files.example.org/a.bin')).toMatchObject({ kind: 'url', url: undefined, query: 'domain:files.example.org' });
});

test('detects Windows file paths and registry keys', () => {
  expect(detectSelection('C:\\Program Files\\Discord\\Discord.exe')).toMatchObject({ kind: 'path', value: 'C:\\Program Files\\Discord\\Discord.exe', query: 'path:"C:\\Program Files\\Discord\\Discord.exe"' });
  expect(detectSelection('"%APPDATA%\\Acme\\config.ini"')).toMatchObject({ kind: 'path', value: '%APPDATA%\\Acme\\config.ini' });
  expect(detectSelection('\\\\server\\share\\file.bin')).toMatchObject({ kind: 'path', value: '\\\\server\\share\\file.bin' });
  expect(detectSelection('HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run')).toMatchObject({ kind: 'registry', label: 'Registry' });
});

test('falls back to plain text and ignores empty selections', () => {
  expect(detectSelection('   ')).toBeNull();
  expect(detectSelection('CreateRemoteThread')).toMatchObject({ kind: 'text', value: 'CreateRemoteThread', query: 'CreateRemoteThread' });
  expect(detectSelection('hello world')).toMatchObject({ kind: 'text', query: '"hello world"' });
});

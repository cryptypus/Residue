import { useContext } from 'react';
import { FileSearch, FolderOpen } from 'lucide-react';
import { api } from './api';
import { open } from './tabs';
import { Foreign, IconButton } from './ui';

export const FileActions = ({ path }: { path: string }) => useContext(Foreign) ? null : <>
  <IconButton icon={FileSearch} label={`Analyze ${path}`} className="size-7!" onClick={() => open({ kind: 'file', path })} />
  <IconButton icon={FolderOpen} label={`Show ${path} in Explorer`} className="size-7!" onClick={() => void api.show_path({ path }).catch(() => {})} />
</>;

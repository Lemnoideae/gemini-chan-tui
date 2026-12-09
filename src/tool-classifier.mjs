import { basename, extname } from 'node:path';

/** @type {Record<string, string[]>} */
export const WORK_POOLS = {
  thinking: ['thinking', 'brainstorm', 'notes', 'holo_panels'],
  coding: ['coding', 'holo_desk', 'holo_panels', 'thinking'],
  notes: ['notes', 'thinking', 'holo_panels'],
  running: ['running', 'holo_panels', 'thinking'],
  wrench: ['wrench', 'holo_panels', 'thinking'],
  reading: ['reading', 'holo_panels', 'thinking'],
  searching: ['searching', 'reading', 'holo_panels'],
  holo_desk: ['holo_desk'], holo_panels: ['holo_panels']
};
const words = (/** @type {string} */ text) => new Set(text.split(' '));
const writes = words('write_file edit_file write_to_file replace_file_content multi_replace_file_content create_file delete_file delete_files write edit patch notebook_edit');
const reads = words('read_file view_file read list_dir list_files view_code_item view_file_outline lookup_skills get_skill_resources quick_outline open_url open_page read_url_content webfetch browse');
const commands = words('run_command bash exec shell terminal command_status send_command_input');
const searches = words('grep_search find_by_name search_web grep glob find search query call_mcp_tool');
const tasks = words('invoke_subagent run_workflow manage_task schedule');
const docExt = words('.md .mdx .markdown .txt .rst .adoc .org .tex .rtf .log .csv .tsv');
const configExt = words('.json .jsonc .yaml .yml .toml .ini .cfg .conf .xml .properties .gradle .nix .tf .hcl .lock .editorconfig');
const cmdSearch = words('rg ripgrep grep egrep fgrep ag ack find fd fdfind which whereis');
const cmdRead = words('cat head tail less more bat ls ll tree stat wc file jq yq ps ss lsof df du date pwd');
const cmdRun = words('node npx tsc eslint prettier vitest jest pytest python python3 gradle gradlew mvn mvnw make cmake ninja gcc g++ clang javac java kotlinc rustc deno');
const cmdWrench = words('apt apt-get pacman yay paru dnf brew gh docker podman kubectl systemctl chmod chown ln mkdir rm mv cp tar unzip curl wget');

/** @param {unknown} rawName @returns {string} */
export function normalizeToolName(rawName) {
  if (typeof rawName !== 'string') return '';
  const name = rawName.trim().toLowerCase().replace(/^(?:(?:client:|default_api:|mcp:[^:]+:)|cortex_step_type_)+/, '');
  return /^[a-z0-9_-]{1,128}$/.test(name) ? name : '';
}
/** @param {unknown} args @param {string[]} keys @returns {string} */
function getArg(args, keys) {
  if (!args || typeof args !== 'object') return '';
  const obj = /** @type {Record<string, unknown>} */ (args);
  for (const key of keys) if (typeof obj[key] === 'string') return /** @type {string} */ (obj[key]);
  return '';
}
/** @param {string} path */
function pathKind(path) {
  const name = basename(path.replace(/\\/g, '/')).toLowerCase();
  const ext = extname(name);
  if (docExt.has(ext) || /^(readme|changelog|history|license|contributing|todo|notes)/.test(name)) return 'doc';
  if (configExt.has(ext) || /^(dockerfile|containerfile|\.env)/.test(name) || words('makefile gnumakefile cmakelists.txt justfile .gitignore .npmrc').has(name)) return 'config';
  return 'code';
}
/** @param {string} command @returns {[string, string]} */
function classifyCommand(command) {
  let input = command.trim();
  for (let i = 0; i < 12; i++) {
    const next = input.replace(/^(?:[A-Za-z_][A-Za-z0-9_]*=\S+\s+|env\s+|sudo\s+|nohup\s+|nice(?:\s+-n\s+\S+)?\s+|timeout\s+\S+\s+)/, '');
    if (next !== input) { input = next; continue; }
    const shell = input.match(/^(?:\S*\/)?(?:bash|sh)\s+-c\s+(['"])([\s\S]*)\1\s*$/);
    if (shell) { input = shell[2]; continue; }
    break;
  }
  const tokens = input.split(/\s+/);
  const cmd = basename(tokens[0] || '').toLowerCase();
  const sub = (tokens[1] || '').toLowerCase();
  if (cmd === 'ast-grep') return tokens.includes('--update-all') ? ['wrench','cmd-wrench'] : ['searching','cmd-search'];
  if (cmd === 'sed' && tokens.some(t => /^-.*i/.test(t))) return ['wrench','cmd-wrench'];
  if (cmdSearch.has(cmd) || (cmd === 'git' && words('grep log blame').has(sub))) return ['searching','cmd-search'];
  if (cmdRead.has(cmd) || (cmd === 'git' && words('status diff show branch tag').has(sub))) return ['reading','cmd-read'];
  if (cmdWrench.has(cmd) || (cmd === 'git' && words('add commit push pull fetch merge rebase cherry-pick checkout switch reset stash worktree').has(sub)) || (words('npm pnpm yarn bun').has(cmd) && words('install ci add remove update').has(sub)) || (words('pip uv poetry').has(cmd) && sub === 'install')) return ['wrench','cmd-wrench'];
  if (cmdRun.has(cmd) || (words('npm pnpm yarn bun').has(cmd) && words('test run exec').has(sub)) || (cmd === 'cargo' && words('test build check run clippy').has(sub)) || (cmd === 'go' && words('test build run').has(sub))) return ['running','cmd-run'];
  return ['running','cmd-generic'];
}
/**
 * @param {{toolName?: unknown, args?: unknown}} input
 * @returns {{tool: string, phase: string, category: string}}
 */
export function classifyToolCall({ toolName, args } = {}) {
  const tool = normalizeToolName(toolName);
  const path = getArg(args, ['Path','path','TargetFile','target_file','AbsolutePath','file_path','filePath','FilePath','filename']);
  const kind = pathKind(path);
  if (writes.has(tool)) {
    const phase = { doc: 'notes', config: 'wrench', code: 'coding' }[kind];
    return {tool, phase, category: `write-${kind}`};
  }
  if (reads.has(tool)) return {tool, phase:'reading', category: `read-${kind === 'doc' || words('open_url open_page read_url_content webfetch browse').has(tool) ? 'doc' : 'code'}`};
  if (commands.has(tool)) { const [phase, category] = classifyCommand(getArg(args, ['CommandLine','command','cmd','script','Input'])); return {tool, phase, category}; }
  if (searches.has(tool)) return {tool, phase:'searching', category:'search'};
  if (tasks.has(tool)) return {tool, phase:'running', category:'task'};
  return {tool, phase:'thinking', category:'thinking'};
}

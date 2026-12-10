// Synthetic, deterministic classifier differential vectors. No real paths or user data are read.
import {readFileSync, writeFileSync} from 'node:fs';
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {classifyToolCall, normalizeToolName} from '../../../src/tool-classifier.mjs';
const repo = join(dirname(fileURLToPath(import.meta.url)), '../../..');
let seed = 0x7e4a913d;
function next() {seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return seed;}
/** @template T @param {T[]} values @returns {T} */
function pick(values) {return values[next() % values.length];}
// Lone surrogates are replaced before calling JS and before recording: classification cannot
// distinguish either from U+FFFD because neither is an ASCII name, separator, extension or flag.
/** @param {string} s */
function wellFormed(s) {return s.replace(/[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/g, '\ufffd');}
/** @param {unknown} v @returns {unknown} */
function wf(v) {
  if (typeof v === 'string') return wellFormed(v);
  if (Array.isArray(v)) return v.map(wf);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [wellFormed(k), wf(x)]));
  return v;
}
const writes = 'write_file edit_file write_to_file replace_file_content multi_replace_file_content create_file delete_file delete_files write edit patch notebook_edit'.split(' ');
const reads = 'read_file view_file read list_dir list_files view_code_item view_file_outline lookup_skills get_skill_resources quick_outline open_url open_page read_url_content webfetch browse'.split(' ');
const commands = 'run_command bash exec shell terminal command_status send_command_input'.split(' ');
const searches = 'grep_search find_by_name search_web grep glob find search query call_mcp_tool'.split(' ');
const tasks = 'invoke_subagent run_workflow manage_task schedule'.split(' ');
const tools = [...writes, ...reads, ...commands, ...searches, ...tasks];
const spaces = ['', ' ', '\t', '\n', '\u00a0', '\u2028', '\ufeff', '\u3000', '\u180e', '\u200b'];
const prefixes = ['', 'client:', 'default_api:', 'mcp:server:', 'cortex_step_type_', 'client:mcp: a :default_api:cortex_step_type_', 'mcp::', 'mcp:a\nb:'];
/** @type {{raw?:unknown, expected:string}[]} */ const normalizations = [];
/** @type {{input:{toolName?:unknown,args?:unknown}, expected:{tool:string,phase:string,category:string}}[]} */ const classifications = [];
/** @param {unknown} raw */
function norm(raw) {raw = wf(raw); normalizations.push({raw, expected: normalizeToolName(raw)});}
/** @param {{toolName?:unknown,args?:unknown}} input */
function classify(input) {input = /** @type {{toolName?:unknown,args?:unknown}} */ (wf(input)); classifications.push({input, expected: classifyToolCall(input)});}
normalizations.push({expected: normalizeToolName(undefined)});
classify({});
for (const raw of [null, true, false, 0, 1.5, [], {}, ['read_file'], 'K', 'İ', 'x'.repeat(128), 'x'.repeat(129), 'write_file\n', '\ud800read_file']) norm(raw);
for (const tool of tools) {
  for (const p of prefixes) for (const s of spaces) {
    const raw = s + p + tool.toUpperCase() + s;
    norm(raw);
    classify({toolName:raw, args:{path:'/w/test.md',command:'git status'}});
  }
}
const exts = '.md .mdx .markdown .txt .rst .adoc .org .tex .rtf .log .csv .tsv .json .jsonc .yaml .yml .toml .ini .cfg .conf .xml .properties .gradle .nix .tf .hcl .lock .editorconfig .rs'.split(' ');
const paths = ['', '/', '///', '.', '..', '/w/..', '/w/.env', '/w/.env.local', '/w/.gitignore', '/w/.npmrc', 'C:\\w\\README.MD', '/w/a.txt/', '/w/.md', '/w/...', '/w/READMEagain', '/w/CHANGELOGx', '/w/HISTORYx', '/w/LICENSEd', '/w/CONTRIBUTINGx', '/w/TODOx', '/w/NOTESx', '/w/dockerfile.dev', '/w/containerfileXYZ', '/w/Makefile', '/w/GNUmakefile', '/w/CMakeLists.txt', '/w/justfile', '/w/a.', '/private/README.md', '/private/build.json', '/private/main.rs', '/private/unknown', ...exts.map(x => '/w/a' + x), ...exts.map(x => '/w/A' + x.toUpperCase())];
const pathKeys = ['Path','path','TargetFile','target_file','AbsolutePath','file_path','filePath','FilePath','filename'];
for (const path of paths) for (const tool of ['write_file','read_file','open_url']) {
  for (const key of pathKeys) classify({toolName:tool,args:{[key]:path}});
  classify({toolName:tool,args:{Path:1,path,TargetFile:'/w/ignored.rs'}});
}
for (const args of [null, 'text', 0, [], ['x'], {}, {Path:null,path:'/w/test.md'}, JSON.parse('{"__proto__":"/w/evil.md","path":"/w/safe.rs"}'), {CommandLine:0,command:'git status',cmd:'rm x'}]) for (const toolName of ['write_file','run_command']) classify({toolName,args});
const cmdSearch = 'rg ripgrep grep egrep fgrep ag ack find fd fdfind which whereis'.split(' ');
const cmdRead = 'cat head tail less more bat ls ll tree stat wc file jq yq ps ss lsof df du date pwd'.split(' ');
const cmdRun = 'node npx tsc eslint prettier vitest jest pytest python python3 gradle gradlew mvn mvnw make cmake ninja gcc g++ clang javac java kotlinc rustc deno'.split(' ');
const cmdWrench = 'apt apt-get pacman yay paru dnf brew gh docker podman kubectl systemctl chmod chown ln mkdir rm mv cp tar unzip curl wget'.split(' ');
const git = 'grep log blame status diff show branch tag add commit push pull fetch merge rebase cherry-pick checkout switch reset stash worktree other'.split(' ').map(s => 'git ' + s);
const npm = ['npm','pnpm','yarn','bun'].flatMap(c => 'install ci add remove update test run exec other'.split(' ').map(s => c + ' ' + s));
const pip = ['pip','uv','poetry'].flatMap(c => ['install','other'].map(s => c + ' ' + s));
const cargo = ['cargo','go'].flatMap(c => 'test build check run clippy other'.split(' ').map(s => c + ' ' + s));
const core = [...cmdSearch,...cmdRead,...cmdRun,...cmdWrench,...git,...npm,...pip,...cargo,'sed -i x','sed -ni x','sed --in-place x','sed -e x','ast-grep run --update-all','ast-grep run','env X=y timeout 5 rg secret','git status','npm test','sudo npm install','bash -c "git log"'];
const commandPrefixes = ['', 'A=1 ', '_X=z ', 'env ', 'sudo ', 'nohup ', 'nice ', 'nice -n 5 ', 'nice -n5 ', 'nice -n 5', 'timeout 5 ', 'timeout 5', 'envx ', 'A= ', 'env=1 ', 'env sudo timeout 3 ', 'env '.repeat(12), 'env '.repeat(13)];
const commandKeys = ['CommandLine','command','cmd','script','Input'];
for (const cmd of core) for (const pre of commandPrefixes) {
  classify({toolName:'run_command',args:{command:pre + cmd}});
  classify({toolName:'bash',args:{CommandLine:null,cmd:pre + cmd}});
}
for (const cmd of core) for (const shell of ['bash','sh','/usr/bin/bash','zsh','xbash']) for (const quote of ["'", '"']) classify({toolName:'run_command',args:{command:`${shell} -c ${quote}${cmd}${quote}`}});
for (const cmd of ['bash -c " git log"','sh -c ""','bash -c "git log" "tail"','bash -c "git log" tail','bash -c "git log','bash -c \'bash -c "git log"\'','/bin/sh -c "env \u00a0git\u2028status"','sed --in-place','sed -ni','ast-grep --update-all',' bash -c " git status" ','bash -c "git status "','nice -n 5','nice -n5 rg','env=1 rg','A= rg','timeout 5','\ud800rg']) for (const key of commandKeys) classify({toolName:'run_command',args:{[key]:cmd}});
for (let i=0; i<2500; i++) {
  const cmd = pick(core), pre = pick(commandPrefixes), space = pick(spaces);
  classify({toolName:pick(commands),args:{command:space + pre + cmd + space}});
}
const output = JSON.stringify({normalizations,classifications}, null, 1) + '\n';
const dest = process.argv.includes('--output') ? process.argv[process.argv.indexOf('--output') + 1] : join(repo, 'crates/gc-core/tests/vectors/classify.json');
if (process.argv.includes('--check')) {if (readFileSync(dest, 'utf8') !== output) throw new Error('classify vectors differ'); console.log('classify vectors OK');} else {writeFileSync(dest, output); console.log(`wrote ${normalizations.length} normalization and ${classifications.length} classification vectors`);}

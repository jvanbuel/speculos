// speculOS chat agent: the Claude Agent SDK behind an AG-UI endpoint.
//
// CopilotKit's runtime serves the AG-UI protocol to the web app's chat;
// @ag-ui/claude-agent-sdk translates between AG-UI and the Agent SDK. The
// agent works like a developer at a terminal: it loads the speculos skill and
// changes the model only through the `speculos` CLI, which sends every edit
// to the running server (live in all browsers, undoable).

import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { serve } from '@hono/node-server';
// The adapter's package.json has no "exports", so Node would load its CommonJS
// build and with it a second copy of @ag-ui/client. Use the ES module build.
import { ClaudeAgentAdapter } from '@ag-ui/claude-agent-sdk/dist/index.mjs';
import { CopilotRuntime } from '@copilotkit/runtime/v2';
import { createCopilotHonoHandler } from '@copilotkit/runtime/v2/hono';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const server = (process.env.SPECULOS_SERVER ?? 'http://127.0.0.1:4321').replace(/\/$/, '');
const port = Number(process.env.SPECULOS_AGENT_PORT ?? 4323);
const model = process.env.SPECULOS_AGENT_MODEL ?? 'claude-opus-5-5';
const bin = process.env.SPECULOS_BIN_DIR ?? resolve(repo, 'target/release');

// Wait for the speculOS server: the agent works on whatever file it serves.
async function serverInfo(): Promise<{ file: string }> {
  for (let warned = false; ; warned = true) {
    try {
      return (await (await fetch(`${server}/api/info`)).json()) as { file: string };
    } catch {
      if (!warned) console.log(`waiting for the speculOS server at ${server}`);
      await new Promise((r) => setTimeout(r, 2000));
    }
  }
}
const info = await serverInfo();
const workdir = dirname(info.file);

const systemPrompt = `You are the architecture assistant inside speculOS, a live, shared C4 and domain model.
People talk to you from the speculOS web app while they look at the diagrams.

- Use the speculos skill. Read the model with \`speculos show\` and \`speculos lint\` before changing it.
- Change the model only with the \`speculos\` CLI. Changes appear live in every browser and can be undone.
- Run one plain \`speculos\` command per shell call, from the current directory: no \`cd\`, pipes or heredocs (they are refused). Pass operations to \`speculos apply\` as one single-quoted JSON argument.
- The model file is ${info.file}. Never edit it directly.
- When the user refers to "this" or "the selected element", use the app context you are given.
- After a change, call the \`show\` tool once, as your last step, to open the view and select what you changed.
- Keep replies short. Say what you changed, not how.`;

const agent = new ClaudeAgentAdapter({
  agentId: 'speculos',
  description: 'Reads and changes the speculOS architecture model',
  model,
  systemPrompt,
  cwd: workdir,
  env: {
    ...process.env,
    PATH: `${bin}:${process.env.PATH ?? ''}`,
    SPECULOS_SERVER: server,
    SPECULOS_FILE: info.file,
  },
  plugins: [{ type: 'local', path: repo, skipMcpDiscovery: true }],
  skills: ['speculos:speculos'],
  tools: ['Bash', 'Read', 'Grep', 'Glob', 'Skill'],
  // Only these run; anything else is denied without asking (there is nobody
  // to ask). Bash is limited to the speculos CLI, reads to the model folder.
  allowedTools: ['Bash(speculos:*)', `Read(/${workdir}/**)`, `Grep(/${workdir}/**)`, `Glob(/${workdir}/**)`],
  permissionMode: 'dontAsk',
  permissionPrompts: 'none',
});

const runtime = new CopilotRuntime({ agents: { default: agent } });
const origins = (process.env.SPECULOS_AGENT_ORIGINS ?? `${server},${server.replace('127.0.0.1', 'localhost')}`).split(',');
const app = createCopilotHonoHandler({ runtime, basePath: '/api/copilotkit', cors: { origin: origins } });

// CORS only stops a browser from reading the reply; a page on another site
// could still start a run. Browsers always send Origin on such requests, so
// refuse any foreign one. Requests without Origin come from local processes.
const fetchHandler = (req: Request) => {
  const origin = req.headers.get('origin');
  if (origin && !origins.includes(origin)) return new Response('origin not allowed', { status: 403 });
  return app.fetch(req);
};

serve({ fetch: fetchHandler, hostname: '127.0.0.1', port }, () => {
  console.log(`speculOS agent on http://127.0.0.1:${port}/api/copilotkit (model ${model}, working in ${workdir})`);
});

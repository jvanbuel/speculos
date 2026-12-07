import { CopilotChat, CopilotKitProvider, useAgentContext, useDefaultRenderTool, useFrontendTool } from '@copilotkit/react-core/v2';
import '@copilotkit/react-core/v2/styles.css';
import { z } from 'zod';

// The chat is CopilotKit's, talking AG-UI to the agent sidecar (agent/). The
// agent changes the model through the speculos CLI; those changes reach this
// page over the normal live WebSocket. The tools below let it steer the view.

interface Props {
  url: string;
  view: string;
  viewTitle?: string;
  selected: { id: string; name: string; kind: string } | null;
  lens: string;
  rev: string | null;
  /** Open a view and/or select, centre and highlight a node; returns what happened. */
  onShow: (view?: string, select?: string) => string;
  onError: (message: string) => void;
}

export function ChatPanel({ url, onError, ...rest }: Props) {
  return (
    <CopilotKitProvider runtimeUrl={url} onError={({ error }) => onError(`Chat agent: ${error.message}`)}>
      <Chat {...rest} />
    </CopilotKitProvider>
  );
}

function Chat({ view, viewTitle, selected, lens, rev, onShow }: Omit<Props, 'url' | 'onError'>) {
  useAgentContext({
    description: 'What the user is looking at in speculOS right now',
    value: { view, viewTitle: viewTitle ?? null, selected, lens, viewingOldRevision: rev },
  });

  // One tool, not two: the AG-UI Claude adapter cannot resume a run that
  // paused on several frontend tool calls at once.
  useFrontendTool(
    {
      name: 'show',
      description: 'Show the user something in their speculOS window: open a view and/or select an element, term or context by id (it is then centred and highlighted; without a view, the view it is drawn in opens). Views are keys like "landscape", "context:<system-id>", "containers:<system-id>", "components:<container-id>", "contextmap" or "domain:<context-id>" (see `speculos views`). Call it at most once per reply, as the last step.',
      parameters: z.object({ view: z.string().optional(), select: z.string().optional() }),
      handler: async ({ view, select }) => onShow(view, select),
    },
    [onShow],
  );

  useDefaultRenderTool({ render: (props) => <ToolCall {...props} /> });

  return <CopilotChat className="chat" labels={{ chatInputPlaceholder: 'Ask about the architecture, or ask for a change…' }} />;
}

const MAX_OUTPUT = 6000;

/** One line per tool call; open it for the full input and output. */
function ToolCall({ name, parameters, status, result }: { name: string; parameters: unknown; status: string; result?: string }) {
  const p = (parameters ?? {}) as Record<string, unknown>;
  const s = (k: string) => (typeof p[k] === 'string' ? (p[k] as string) : undefined);
  const tool = name.replace(/^mcp__ag_ui__/, '');
  // The line says what the call does; Bash calls carry their own description.
  const summary =
    tool === 'Bash' ? (s('description') ?? s('command')) :
    tool === 'Skill' ? [s('skill'), s('args')].filter(Boolean).join(' ') :
    (s('file_path') ?? s('pattern') ?? [s('view'), s('select')].filter(Boolean).join(' · '));
  const input = tool === 'Bash' ? s('command') : JSON.stringify(p, null, 2);
  const output = result && result.length > MAX_OUTPUT ? `${result.slice(0, MAX_OUTPUT)}\n… (${result.length - MAX_OUTPUT} more characters)` : result;
  return (
    <details className={`tool-call${status === 'complete' ? '' : ' running'}`}>
      <summary>
        <span className="tool-name">{tool}</span> <span className="tool-summary">{summary}</span>
      </summary>
      {input && <pre className="tool-io">{input}</pre>}
      {output && <pre className="tool-io tool-out">{output}</pre>}
    </details>
  );
}

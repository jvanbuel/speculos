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
  onNavigate: (view: string) => void;
  onSelect: (id: string | null) => void;
  onError: (message: string) => void;
}

export function ChatPanel({ url, onError, ...rest }: Props) {
  return (
    <CopilotKitProvider runtimeUrl={url} onError={({ error }) => onError(`Chat agent: ${error.message}`)}>
      <Chat {...rest} />
    </CopilotKitProvider>
  );
}

function Chat({ view, viewTitle, selected, lens, rev, onNavigate, onSelect }: Omit<Props, 'url' | 'onError'>) {
  useAgentContext({
    description: 'What the user is looking at in speculOS right now',
    value: { view, viewTitle: viewTitle ?? null, selected, lens, viewingOldRevision: rev },
  });

  // One tool, not two: the AG-UI Claude adapter cannot resume a run that
  // paused on several frontend tool calls at once.
  useFrontendTool(
    {
      name: 'show',
      description: 'Show the user something in their speculOS window: open a view and/or select an element. Views are keys like "landscape", "context:<system-id>", "containers:<system-id>", "components:<container-id>", "contextmap" or "domain:<context-id>" (see `speculos views`). Call it at most once per reply, as the last step.',
      parameters: z.object({ view: z.string().optional(), select: z.string().optional() }),
      handler: async ({ view, select }) => {
        if (view) onNavigate(view);
        if (select) onSelect(select);
        return [view && `opened ${view}`, select && `selected ${select}`].filter(Boolean).join(', ') || 'nothing to show';
      },
    },
    [onNavigate, onSelect],
  );

  useDefaultRenderTool({
    render: ({ name, parameters, status }) => {
      const p = (parameters ?? {}) as Record<string, string | undefined>;
      const detail = p.command ?? p.skill ?? p.file_path ?? p.pattern ?? [p.view, p.select].filter(Boolean).join(' · ');
      return (
        <div className={`tool-call${status === 'complete' ? '' : ' running'}`}>
          <span className="tool-name">{name.replace(/^mcp__ag_ui__/, '')}</span> <code>{detail}</code>
        </div>
      );
    },
  });

  return <CopilotChat className="chat" labels={{ chatInputPlaceholder: 'Ask about the architecture, or ask for a change…' }} />;
}

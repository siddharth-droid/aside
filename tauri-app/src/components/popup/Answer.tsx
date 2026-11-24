import { useRef, type ReactNode } from "react";
import Markdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { openUrl } from "@tauri-apps/plugin-opener";
import { rehypeWords, splitHeadline } from "@/lib/words";
import { CopyButton } from "./CopyButton";

const focusRing = "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-caret";
const block = "my-paragraph first:mt-0 last:mb-0";
const heading = "mt-4 mb-1.5 first:mt-0 last:mb-0 text-heading text-title";

function CodeBlock({ children }: { children?: ReactNode }) {
  const pre = useRef<HTMLPreElement>(null);
  return (
    <div className={`group/code relative ${block}`}>
      <pre
        ref={pre}
        className="overflow-x-auto rounded-code bg-code px-3 py-2.5 font-mono text-code text-ink shadow-[inset_0_0_0_1px_var(--code-edge)] [scrollbar-color:var(--fill-strong)_transparent] [scrollbar-width:thin] [&_code]:rounded-none [&_code]:bg-transparent [&_code]:p-0"
      >
        {children}
      </pre>
      <CopyButton
        label="Copy code"
        getText={() => pre.current?.textContent ?? ""}
        className="absolute top-1.5 right-1.5 opacity-0 group-hover/code:opacity-100 has-focus-visible:opacity-100"
      />
    </div>
  );
}

const components: Components = {
  p: ({ children }) => <p className={block}>{children}</p>,
  h1: ({ children }) => <h1 className={heading}>{children}</h1>,
  h2: ({ children }) => <h2 className={heading}>{children}</h2>,
  h3: ({ children }) => <h3 className={heading}>{children}</h3>,
  h4: ({ children }) => <h4 className={heading}>{children}</h4>,
  h5: ({ children }) => <h5 className={heading}>{children}</h5>,
  h6: ({ children }) => <h6 className={heading}>{children}</h6>,
  ul: ({ children }) => <ul className={`${block} list-disc pl-list-indent marker:text-muted [li_&]:my-0`}>{children}</ul>,
  ol: ({ children }) => <ol className={`${block} list-decimal pl-list-indent marker:text-muted [li_&]:my-0`}>{children}</ol>,
  blockquote: ({ children }) => <blockquote className={`${block} border-l pl-3 text-muted`}>{children}</blockquote>,
  hr: () => <hr className="my-4 border-t" />,
  strong: ({ children }) => <strong className="font-semibold text-title">{children}</strong>,
  a: ({ href, children }) => (
    <a
      href={href}
      onClick={(e) => {
        e.preventDefault();
        if (href && /^https?:\/\//i.test(href)) openUrl(href).catch(() => {});
      }}
      className={`cursor-pointer rounded-small text-link underline decoration-current/40 decoration-1 underline-offset-3 transition-colors duration-(--duration-fade) hover:decoration-current ${focusRing}`}
    >
      {children}
    </a>
  ),
  code: ({ children }) => <code className="rounded-small bg-fill px-1 py-px font-mono text-code text-ink">{children}</code>,
  pre: ({ children }) => <CodeBlock>{children}</CodeBlock>,
  table: ({ children }) => (
    <div className={`${block} overflow-x-auto`}>
      <table className="w-full border-collapse">{children}</table>
    </div>
  ),
  th: ({ children }) => <th className="border-b py-1.5 pr-3 text-left text-meta font-medium text-muted">{children}</th>,
  td: ({ children }) => <td className="border-b py-1.5 pr-3 align-top tabular-nums">{children}</td>,
};

const headlineComponents: Components = { ...components, p: ({ children }) => <p className="headline">{children}</p> };

export function Answer({ text, complete }: { text: string; complete: boolean }) {
  const { headline, rest } = splitHeadline(text);
  return (
    <div className="group/answer">
      {headline && (
        <Markdown remarkPlugins={[remarkGfm]} rehypePlugins={[rehypeWords]} components={headlineComponents}>
          {headline}
        </Markdown>
      )}
      {rest && (
        <Markdown remarkPlugins={[remarkGfm]} rehypePlugins={[rehypeWords]} components={components}>
          {rest}
        </Markdown>
      )}
      {complete && (
        <div className="mt-1 flex justify-end">
          <CopyButton
            label="Copy answer"
            getText={() => text}
            className="opacity-0 group-hover/answer:opacity-100 has-focus-visible:opacity-100"
          />
        </div>
      )}
    </div>
  );
}

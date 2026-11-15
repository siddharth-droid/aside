import { useRef, type ReactNode } from "react";
import Markdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { openUrl } from "@tauri-apps/plugin-opener";
import { CopyButton } from "./CopyButton";

const focusRing = "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent";
const block = "my-paragraph first:mt-0 last:mb-0";
const heading = `${block} text-heading`;

function CodeBlock({ children }: { children?: ReactNode }) {
  const pre = useRef<HTMLPreElement>(null);
  return (
    <div className={`group/code relative ${block}`}>
      <pre
        ref={pre}
        className="overflow-x-auto rounded-control border bg-haze p-3 font-mono text-code [&_code]:rounded-none [&_code]:bg-transparent [&_code]:p-0"
      >
        {children}
      </pre>
      <CopyButton
        label="Copy code"
        getText={() => pre.current?.textContent ?? ""}
        className="absolute top-1 right-1 opacity-0 group-hover/code:opacity-100 focus-visible:opacity-100"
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
  ul: ({ children }) => <ul className={`${block} list-disc pl-list-indent [li_&]:my-0`}>{children}</ul>,
  ol: ({ children }) => <ol className={`${block} list-decimal pl-list-indent [li_&]:my-0`}>{children}</ol>,
  blockquote: ({ children }) => <blockquote className={`${block} border-l-2 pl-3 text-graphite`}>{children}</blockquote>,
  hr: () => <hr className={`${block} border-t`} />,
  // Links open in the default browser, never inside the popup; only http(s) is allowed.
  a: ({ href, children }) => (
    <a
      href={href}
      onClick={(e) => {
        e.preventDefault();
        if (href && /^https?:\/\//i.test(href)) openUrl(href).catch(() => {});
      }}
      className={`cursor-pointer rounded-small text-accent underline ${focusRing}`}
    >
      {children}
    </a>
  ),
  code: ({ children }) => <code className="rounded-small bg-haze px-1 font-mono text-code">{children}</code>,
  pre: ({ children }) => <CodeBlock>{children}</CodeBlock>,
  table: ({ children }) => (
    <div className={`${block} overflow-x-auto`}>
      <table className="w-full border-collapse">{children}</table>
    </div>
  ),
  th: ({ children }) => <th className="border-b py-1 pr-3 text-left text-meta font-normal text-graphite">{children}</th>,
  td: ({ children }) => <td className="border-b py-1 pr-3 align-top">{children}</td>,
};

/** A markdown answer. The copy button shows on hover or keyboard focus once `complete`. */
export function Answer({ text, complete }: { text: string; complete: boolean }) {
  return (
    <div className="group/answer">
      <Markdown remarkPlugins={[remarkGfm]} components={components}>
        {text}
      </Markdown>
      {complete && (
        <div className="mt-1 flex justify-end">
          <CopyButton
            label="Copy answer"
            getText={() => text}
            className="opacity-0 group-hover/answer:opacity-100 focus-visible:opacity-100"
          />
        </div>
      )}
    </div>
  );
}

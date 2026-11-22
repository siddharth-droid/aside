export function StatusLine({ text }: { text: string }) {
  return (
    <p role="status" className="truncate text-body text-muted">
      {text}
    </p>
  );
}

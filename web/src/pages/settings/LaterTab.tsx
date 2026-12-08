/** Empty box for a settings tab that arrives in a later version (rule 85). */
export function LaterTab({ slug, title }: { slug: string; title: string }) {
  const p = `settings.${slug}`;
  return (
    <div className="card wide" data-ui="card" data-prr={`${p}.empty`}>
      <div className="ch" data-ui="card-header" data-prr={`${p}.empty.header`}>
        <h2 data-prr={`${p}.empty.header.title`}>{title}</h2>
      </div>
      <div className="cb" data-prr={`${p}.empty.body`}>
        <span data-text="secondary" data-prr={`${p}.empty.body.text`}>Comes in a later version</span>
      </div>
    </div>
  );
}

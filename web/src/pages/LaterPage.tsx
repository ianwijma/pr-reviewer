/** Empty box for screens that arrive in a later version (rule 85). */
export function LaterPage({ screen, title }: { screen: string; title: string }) {
  return (
    <div className="flex-1 min-w-0 m-2" data-prr={`${screen}.content`}>
      <div className="card" data-ui="card" data-prr={`${screen}.empty`}>
        <div className="ch" data-ui="card-header" data-prr={`${screen}.empty.header`}>
          <h2 data-prr={`${screen}.empty.header.title`}>{title}</h2>
        </div>
        <div className="cb p-4" data-prr={`${screen}.empty.body`}>
          <span data-text="secondary" data-prr={`${screen}.empty.body.text`}>Comes in a later version</span>
        </div>
      </div>
    </div>
  );
}

export const BulkPage = () => <LaterPage screen="bulk" title="Bulk" />;
export const JobsPage = () => <LaterPage screen="ai-jobs" title="AI jobs" />;
export const MetricsPage = () => <LaterPage screen="metrics" title="Metrics" />;
export const AuditPage = () => <LaterPage screen="audit" title="Audit log" />;

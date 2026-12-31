namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>What the settings page shows about abook.link, and what it can ask for.</summary>
public sealed class AbookLinkStatus(
    AbookLinkBudget budget,
    AbookLinkSchedule schedule,
    AbookLinkFirstList first,
    AbookLinkNotFoundList notFound) : IAbookLinkStatus
{
    public AbookLinkUsage Usage => budget.Usage;

    public AbookLinkPlan Plan => new(schedule.Next, first.Items.Count, schedule.Latest);

    public IReadOnlyList<AbookLinkNotFound> NotFound => notFound.Items;

    public void Forget(long? id) => notFound.Remove(id);

    public void PutFirst(IReadOnlyList<AbookLinkFirst> books) => first.Replace(books);

    public void GetOneNow() => schedule.AskNow();
}

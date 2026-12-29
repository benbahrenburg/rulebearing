namespace Shop.Domain.Entities;

public sealed class Invoice
{
    public decimal Total { get; private set; }

    public void Add(decimal amount) => Total += amount;
}

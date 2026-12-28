using System.Net.Http;

namespace Shop.Api.Clients;

public sealed class WarehouseClient
{
    public HttpResponseMessage Ping() => new();
}

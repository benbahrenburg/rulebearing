using System.Net.Http;

namespace Shop.Api.Endpoints;

public static class OrderEndpoints
{
    public static string List() => "orders";

    public static HttpResponseMessage Proxy() => Forward();

    private static HttpResponseMessage Forward() => new();
}

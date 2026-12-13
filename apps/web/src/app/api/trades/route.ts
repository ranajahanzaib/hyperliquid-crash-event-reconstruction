const resources = new Set(["trades", "distribution", "flow", "large", "markets"]);

export async function GET(request: Request) {
  const incoming = new URL(request.url);
  const resource = incoming.searchParams.get("resource") ?? "trades";
  if (!resources.has(resource)) {
    return Response.json({ error: "Unknown trade resource." }, { status: 400 });
  }

  const params = new URLSearchParams(incoming.searchParams);
  params.delete("resource");
  const endpoint = resource === "markets" ? "/api/v1/markets" : resource === "trades" ? "/api/v1/trades" : `/api/v1/trades/${resource}`;
  const upstream = new URL(`${endpoint}?${params.toString()}`, process.env.CRASH_API_URL ?? "http://localhost:8080");

  try {
    const response = await fetch(upstream, { cache: "no-store" });
    return new Response(response.body, {
      status: response.status,
      headers: { "Content-Type": response.headers.get("Content-Type") ?? "application/json" },
    });
  } catch {
    return Response.json({ error: "The trade API is unavailable." }, { status: 503 });
  }
}

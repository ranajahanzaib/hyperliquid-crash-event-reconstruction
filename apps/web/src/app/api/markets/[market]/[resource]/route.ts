export async function GET(request: Request, context: { params: Promise<{ market: string; resource: string }> }) {
  const { market, resource } = await context.params;
  if (!["investigation", "candles"].includes(resource) || !market || market.length > 64 || !/^[a-zA-Z0-9:_/@.-]+$/.test(market)) {
    return Response.json({ error: "Invalid market resource." }, { status: 400 });
  }
  const incoming = new URL(request.url);
  const params = new URLSearchParams();
  if (resource === "candles") {
    for (const key of ["interval", "limit", "offset"]) {
      const value = incoming.searchParams.get(key);
      if (value !== null) params.set(key, value);
    }
  }
  const upstream = new URL("/api/v1/markets/" + encodeURIComponent(market) + "/" + resource, process.env.CRASH_API_URL ?? "http://localhost:8080");
  upstream.search = params.toString();
  try {
    const response = await fetch(upstream, { cache: "no-store", signal: request.signal });
    return new Response(response.body, { status: response.status, headers: { "Content-Type": "application/json" } });
  } catch {
    return Response.json({ error: "The market API is unavailable." }, { status: 503 });
  }
}

export async function GET(request: Request) {
  const market = new URL(request.url).searchParams.get("market") ?? "";
  if (!market || market.length > 64 || !/^[a-zA-Z0-9:_/@.-]+$/.test(market)) {
    return Response.json({ error: "Invalid market." }, { status: 400 });
  }
  const upstream = new URL("/api/v1/overview/series", process.env.CRASH_API_URL ?? "http://localhost:8080");
  upstream.searchParams.set("market", market);
  try {
    const response = await fetch(upstream, { cache: "no-store", signal: request.signal });
    return new Response(response.body, { status: response.status, headers: { "Content-Type": "application/json" } });
  } catch {
    return Response.json({ error: "Market series unavailable." }, { status: 503 });
  }
}

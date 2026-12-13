const resources = new Set(["fills", "summary", "timeline", "distribution", "markets", "heatmap", "impact"]);

export async function GET(request: Request) {
  const incoming = new URL(request.url);
  const resource = incoming.searchParams.get("resource") ?? "fills";
  if (!resources.has(resource)) {
    return Response.json({ error: "Unknown liquidation resource." }, { status: 400 });
  }

  const params = new URLSearchParams(incoming.searchParams);
  params.delete("resource");
  const endpoint = resource === "fills" ? "" : `/${resource}`;
  const upstream = new URL(
    `/api/v1/liquidations${endpoint}?${params.toString()}`,
    process.env.CRASH_API_URL ?? "http://localhost:8080",
  );

  try {
    const response = await fetch(upstream, { cache: "no-store" });
    return new Response(response.body, {
      status: response.status,
      headers: { "Content-Type": response.headers.get("Content-Type") ?? "application/json" },
    });
  } catch {
    return Response.json({ error: "The liquidation API is unavailable." }, { status: 503 });
  }
}

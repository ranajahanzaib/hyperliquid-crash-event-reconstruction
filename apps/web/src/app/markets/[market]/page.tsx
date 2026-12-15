import { Shell } from "../../components";
import { MarketInvestigation } from "./MarketInvestigation";

export default async function MarketPage({ params }: { params: Promise<{ market: string }> }) {
  const { market } = await params;
  return <Shell active="/markets"><MarketInvestigation key={market} market={market} /></Shell>;
}

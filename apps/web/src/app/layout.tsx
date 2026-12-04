import type { Metadata } from "next";
import "./globals.css";
export const metadata: Metadata = {
  title: "Crash Reconstruction · Hyperliquid, October 10 2025",
  description:
    "Forensic reconstruction of Hyperliquid perpetual-market executions and liquidations on October 10, 2025.",
};
export default function RootLayout({
  children,
}: Readonly<{ children: React.ReactNode }>) {
  return (
    <html lang="en">
      <body>{children}</body>
    </html>
  );
}

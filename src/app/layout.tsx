import type { Metadata } from "next";
import Navigation from "@/components/navigation";
import "./globals.css";

export const metadata: Metadata = {
  title: "YouFinance",
  description: "Personal finance management",
};

export default function RootLayout({
  children,
}: {
  children: React.ReactNode;
}) {
  return (
    <html lang="en" suppressHydrationWarning>
      <body className="bg-plane">
        <Navigation />
        <main className="mx-auto max-w-[100rem] px-6 py-5">{children}</main>
      </body>
    </html>
  );
}

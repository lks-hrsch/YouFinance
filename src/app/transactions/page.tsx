"use client";

import PageHeader from "@/components/shared/page-header";
import TransactionListComponent from "@/components/transaction-list";

export default function TransactionsPage() {
  return (
    <>
      <PageHeader title="Transactions" />
      <TransactionListComponent />
    </>
  );
}

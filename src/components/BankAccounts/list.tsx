"use client";

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-shell";
import { FolderOpen, RefreshCw, ShieldCheck, Trash2 } from "lucide-react";
import type React from "react";
import { useCallback, useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader } from "@/components/ui/card";
import {
  type BankAccountSyncReport,
  type BankAccountWithProvider,
  type BankConnectionEvent,
  BankConnectionStatus,
} from "../../models/typeshare_definitions";

// Deleting these accounts only removes them from the app.
const LOCALLY_DELETED_PROVIDERS = ["LocalCSV", "LocalMTA", "Rentablo"];

const TABLE_HEAD = [
  "ID",
  "Title",
  "Institution ID",
  "Account ID",
  "IBAN",
  "Last Synced",
  "Actions",
];

function getRelativeTime(isoString: string | null | undefined): string {
  if (!isoString) {
    return "Never synced";
  }

  const date = new Date(isoString);
  const now = new Date();
  const diffMs = now.getTime() - date.getTime();
  const diffMins = Math.floor(diffMs / 60_000);
  const diffHours = Math.floor(diffMs / 3_600_000);
  const diffDays = Math.floor(diffMs / 86_400_000);

  if (diffMins < 1) {
    return "Just now";
  }
  if (diffMins < 60) {
    return `${diffMins}m ago`;
  }
  if (diffHours < 24) {
    return `${diffHours}h ago`;
  }
  if (diffDays < 30) {
    return `${diffDays}d ago`;
  }

  return date.toLocaleDateString();
}

function getConnectionTitle(item: BankAccountWithProvider): string {
  const { bank_connection_id, institution_id } = item.bank_account_provider;
  switch (item.provider_name) {
    case "LocalCSV":
      return "Local CSV Provider";
    case "LocalMTA":
      return "Local MTA Provider";
    case "Rentablo":
      return `Rentablo: ${institution_id ?? bank_connection_id}`;
    default:
      return `Bank Connection: ${bank_connection_id}`;
  }
}

function describeConnectionEvent(event: BankConnectionEvent): string {
  switch (event.status) {
    case BankConnectionStatus.Importing:
      return "Rentablo is loading your bank's data. This can take a few minutes.";
    case BankConnectionStatus.Cancelled:
      return "The web form was closed without connecting a bank.";
    case BankConnectionStatus.Failed:
      return event.message ?? "The bank could not be connected.";
    default:
      return event.is_update
        ? "Access confirmed. Sync to load new transactions."
        : "Bank connected. Sync to load its transactions.";
  }
}

/** Replaces what is known about the checked connections and keeps the others. */
function updateUnconfirmed(
  previous: Set<string>,
  checkedIds: string[],
  unconfirmedIds: string[]
): Set<string> {
  const others = [...previous].filter((id) => !checkedIds.includes(id));
  return new Set([...others, ...unconfirmedIds]);
}

interface BankAccountsListProps {
  refreshTrigger?: number;
}

const BankAccountsList: React.FC<BankAccountsListProps> = ({
  refreshTrigger = 0,
}) => {
  const [groupedAccounts, setGroupedAccounts] = useState<
    Record<string, BankAccountWithProvider[]>
  >({});
  const [syncingIds, setSyncingIds] = useState<Set<string | number>>(new Set());

  const [notice, setNotice] = useState<string>("");
  const [unconfirmedIds, setUnconfirmedIds] = useState<Set<string>>(new Set());

  const fetchAccounts = useCallback(() => {
    invoke("get_banking_accounts")
      .then((rustBankAccounts: unknown) => {
        const bankAccounts = rustBankAccounts as BankAccountWithProvider[];
        const grouped = bankAccounts.reduce(
          (acc, item) => {
            const key = item.bank_account_provider.bank_connection_id;
            if (!acc[key]) {
              acc[key] = [];
            }
            acc[key].push(item);
            return acc;
          },
          {} as Record<string, BankAccountWithProvider[]>
        );
        setGroupedAccounts(grouped);
      })
      .catch((error) => {
        console.error("Failed to fetch accounts:", error);
      });
  }, []);

  useEffect(() => {
    fetchAccounts();
  }, [fetchAccounts, refreshTrigger]);

  useEffect(() => {
    const listening = listen<BankConnectionEvent>(
      "rentablo-connection",
      ({ payload }) => {
        setNotice(describeConnectionEvent(payload));
        if (payload.status === BankConnectionStatus.Finished) {
          setUnconfirmedIds((prev) =>
            updateUnconfirmed(prev, payload.bank_connection_ids, [])
          );
          fetchAccounts();
        }
      }
    );
    return () => {
      listening.then((stopListening) => stopListening());
    };
  }, [fetchAccounts]);

  const showReport = (report: BankAccountSyncReport, checkedIds: string[]) => {
    setNotice(report.messages.join("\n"));
    setUnconfirmedIds((prev) =>
      updateUnconfirmed(prev, checkedIds, report.needs_confirmation)
    );
  };

  const handleReconfirm = async (bankConnectionId: string) => {
    try {
      const link = await invoke<string>("confirm_rentablo_connection", {
        bankConnectionId,
      });
      await open(link);
      setNotice("Continue in your browser to confirm the access.");
    } catch (reason) {
      setNotice(String(reason));
    }
  };

  const handleDelete = (item: BankAccountWithProvider) => {
    if (LOCALLY_DELETED_PROVIDERS.includes(item.provider_name)) {
      invoke("delete_bank_account", { accountId: item.bank_account.id })
        .then(() => fetchAccounts())
        .catch((error) =>
          console.error("Failed to delete local account:", error)
        );
    } else {
      invoke("disconnect_bank_account", {
        providerTitle: item.provider_name,
        bankConnectionId: item.bank_account_provider.bank_connection_id,
      })
        .then(() => fetchAccounts())
        .catch((error) =>
          console.error("Failed to disconnect bank account:", error)
        );
    }
  };

  const handleOpenFolder = (item: BankAccountWithProvider) => {
    if (item.bank_account_provider.institution_id && item.bank_account.iban) {
      invoke("open_account_directory", {
        bankName: item.bank_account_provider.institution_id,
        iban: item.bank_account.iban,
      }).catch((error) => {
        console.error("Failed to open directory:", error);
      });
    }
  };

  const handleSyncAccount = (accountId: number, bankConnectionId: string) => {
    setSyncingIds((prev) => new Set(prev).add(accountId));
    invoke<BankAccountSyncReport>("sync_account", {
      targetAccountId: accountId,
    })
      .then((report) => {
        showReport(report, [bankConnectionId]);
        fetchAccounts();
      })
      .catch((error) => {
        setNotice(String(error));
      })
      .finally(() => {
        setSyncingIds((prev) => {
          const next = new Set(prev);
          next.delete(accountId);
          return next;
        });
      });
  };

  const handleSyncProvider = (providerId: number, bankConnectionId: string) => {
    setSyncingIds((prev) => new Set(prev).add(bankConnectionId));
    invoke<BankAccountSyncReport>("sync_provider_accounts", { pId: providerId })
      .then((report) => {
        const checkedIds = Object.values(groupedAccounts)
          .flat()
          .map((item) => item.bank_account_provider)
          .filter((link) => link.provider_id === providerId)
          .map((link) => link.bank_connection_id);
        showReport(report, checkedIds);
        fetchAccounts();
      })
      .catch((error) => {
        setNotice(String(error));
      })
      .finally(() => {
        setSyncingIds((prev) => {
          const next = new Set(prev);
          next.delete(bankConnectionId);
          return next;
        });
      });
  };

  return (
    <div className="space-y-4">
      {notice && (
        <p
          className="whitespace-pre-line rounded border bg-slate-50 p-3 text-slate-700 text-sm"
          role="status"
        >
          {notice}
        </p>
      )}
      {Object.entries(groupedAccounts).map(([bankConnectionId, items]) => {
        const firstItem = items[0];
        const isSyncingProvider = syncingIds.has(bankConnectionId);

        return (
          <Card key={bankConnectionId}>
            <CardHeader className="flex flex-row items-center justify-between border-b bg-slate-50/50 px-6 py-3">
              <h3 className="font-semibold text-slate-900 text-sm uppercase tracking-wider">
                {getConnectionTitle(firstItem)}
              </h3>
              {firstItem.provider_name === "Rentablo" && (
                <Button
                  className="mr-2 ml-auto h-8 gap-2 text-xs"
                  onClick={() => handleReconfirm(bankConnectionId)}
                  size="sm"
                  title="Confirm the access to your bank again"
                  variant={
                    unconfirmedIds.has(bankConnectionId) ? "default" : "ghost"
                  }
                >
                  <ShieldCheck className="size-3" />
                  Reconfirm
                </Button>
              )}
              <Button
                className="h-8 gap-2 text-xs"
                disabled={isSyncingProvider}
                onClick={() =>
                  handleSyncProvider(
                    firstItem.bank_account_provider.provider_id,
                    bankConnectionId
                  )
                }
                size="sm"
                variant="outline"
              >
                <RefreshCw
                  className={`size-3 ${isSyncingProvider ? "animate-spin" : ""}`}
                />
                {isSyncingProvider ? "Syncing..." : "Sync All"}
              </Button>
            </CardHeader>
            <CardContent className="p-0">
              <div className="overflow-x-auto">
                <table className="w-full min-w-max table-auto text-left">
                  <thead>
                    <tr className="border-b bg-slate-50">
                      {TABLE_HEAD.map((head) => (
                        <th
                          className="p-4 font-normal text-slate-600 text-xs leading-none"
                          key={head}
                        >
                          {head}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {items.map((item, index) => {
                      const {
                        bank_account,
                        bank_account_provider,
                        provider_name,
                      } = item;
                      const isLast = index === items.length - 1;
                      const classes = isLast
                        ? "p-4"
                        : "border-b border-slate-100 p-4";
                      const isSyncingAccount = syncingIds.has(
                        bank_account_provider.id
                      );

                      return (
                        <tr
                          className="transition-colors hover:bg-slate-50"
                          key={bank_account.id}
                        >
                          <td className={classes}>
                            <span className="font-normal text-slate-700 text-sm">
                              {bank_account.id}
                            </span>
                          </td>
                          <td className={classes}>
                            <span className="font-medium text-slate-900 text-sm">
                              {bank_account.name}
                            </span>
                          </td>
                          <td className={classes}>
                            <span className="font-normal text-slate-600 text-sm">
                              {bank_account_provider.institution_id}
                            </span>
                          </td>
                          <td className={classes}>
                            <span className="font-normal text-slate-600 text-sm">
                              {bank_account_provider.external_account_id}
                            </span>
                          </td>
                          <td className={classes}>
                            <span className="rounded bg-slate-100 px-1.5 py-0.5 font-mono text-slate-500 text-xs">
                              {bank_account.iban}
                            </span>
                          </td>
                          <td className={classes}>
                            <span className="font-normal text-slate-600 text-sm">
                              {getRelativeTime(
                                bank_account_provider.last_synced_at
                              )}
                            </span>
                          </td>
                          <td className={classes}>
                            <div className="flex gap-2">
                              <Button
                                className="size-8 text-slate-700 hover:text-blue-600"
                                disabled={isSyncingAccount}
                                onClick={() =>
                                  handleSyncAccount(
                                    bank_account_provider.id,
                                    bankConnectionId
                                  )
                                }
                                size="icon"
                                title="Sync Transactions"
                                variant="ghost"
                              >
                                <RefreshCw
                                  className={`size-4 ${isSyncingAccount ? "animate-spin" : ""}`}
                                />
                              </Button>
                              {(provider_name === "LocalCSV" ||
                                provider_name === "LocalMTA") && (
                                <Button
                                  className="size-8 text-slate-700 hover:text-emerald-600"
                                  onClick={() => handleOpenFolder(item)}
                                  size="icon"
                                  title="Open in Finder"
                                  variant="ghost"
                                >
                                  <FolderOpen className="size-4" />
                                </Button>
                              )}
                              <Button
                                className="size-8 text-slate-900 hover:text-red-600"
                                onClick={() => handleDelete(item)}
                                size="icon"
                                title="Delete Account"
                                variant="ghost"
                              >
                                <Trash2 className="size-4" />
                              </Button>
                            </div>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            </CardContent>
          </Card>
        );
      })}
    </div>
  );
};

export default BankAccountsList;

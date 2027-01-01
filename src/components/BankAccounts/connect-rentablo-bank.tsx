"use client";

import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-shell";
import { Plus } from "lucide-react";
import type React from "react";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import type {
  BankConnectionInfo,
  BankInfo,
} from "@/models/typeshare_definitions";

const SEARCH_DELAY_MS = 300;
const MIN_SEARCH_LENGTH = 2;

/** Finds a bank at Rentablo and opens its web form. The accounts arrive through BankAccountsList. */
const ConnectRentabloBank: React.FC = () => {
  const [query, setQuery] = useState<string>("");
  const [banks, setBanks] = useState<BankInfo[] | null>(null);
  const [selected, setSelected] = useState<BankInfo | null>(null);
  const [message, setMessage] = useState<string>("");
  const [isOpening, setIsOpening] = useState<boolean>(false);

  useEffect(() => {
    setBanks(null);
    if (query.trim().length < MIN_SEARCH_LENGTH) {
      return;
    }
    let isCurrent = true;
    const timer = setTimeout(async () => {
      try {
        const found = await invoke<BankInfo[]>("search_rentablo_banks", {
          query,
        });
        if (isCurrent) {
          setBanks(found);
          setMessage("");
        }
      } catch (reason) {
        if (isCurrent) {
          setMessage(String(reason));
        }
      }
    }, SEARCH_DELAY_MS);
    return () => {
      isCurrent = false;
      clearTimeout(timer);
    };
  }, [query]);

  const handleConnect = async () => {
    if (!selected) {
      return;
    }
    setIsOpening(true);
    try {
      const { link } = await invoke<BankConnectionInfo>(
        "connect_bank_account_phase_1",
        { providerTitle: "Rentablo", institutionId: selected.id }
      );
      await open(link);
      setMessage(
        "Continue in your browser. Your accounts appear above afterwards."
      );
    } catch (reason) {
      setMessage(String(reason));
    } finally {
      setIsOpening(false);
    }
  };

  return (
    <>
      <div className="space-y-2">
        <Label htmlFor="rentablo-bank">Bank</Label>
        <Input
          className="max-w-sm"
          id="rentablo-bank"
          onChange={(e) => {
            setQuery(e.target.value);
            setSelected(null);
          }}
          placeholder="Name, BIC or bank code"
          value={query}
        />
        {banks?.length === 0 && (
          <p className="text-slate-500 text-sm">No bank found.</p>
        )}
        {banks && banks.length > 0 && (
          <ul className="max-h-60 max-w-sm overflow-y-auto rounded-md border">
            {banks.map((bank) => (
              <li key={bank.id}>
                <button
                  aria-pressed={bank.id === selected?.id}
                  className="w-full px-3 py-2 text-left text-sm hover:bg-slate-50 aria-pressed:bg-slate-100 aria-pressed:font-medium"
                  onClick={() => setSelected(bank)}
                  type="button"
                >
                  {bank.name}
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
      <Button
        className="w-full"
        disabled={!selected || isOpening}
        onClick={handleConnect}
      >
        <Plus className="mr-2 size-4" />
        {isOpening ? "Opening..." : `Connect ${selected?.name ?? "Bank"}`}
      </Button>
      {message && (
        <p className="text-slate-700 text-sm" role="status">
          {message}
        </p>
      )}
    </>
  );
};

export default ConnectRentabloBank;

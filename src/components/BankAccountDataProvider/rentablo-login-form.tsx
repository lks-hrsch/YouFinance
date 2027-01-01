"use client";

import { invoke } from "@tauri-apps/api/core";
import type React from "react";
import { type FormEvent, useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { RentabloEnvironment } from "@/models/typeshare_definitions";

interface RentabloLoginFormProps {
  initialEnvironment?: RentabloEnvironment;
  onSignedIn: () => void;
}

const RentabloLoginForm: React.FC<RentabloLoginFormProps> = ({
  initialEnvironment = RentabloEnvironment.Sandbox,
  onSignedIn,
}) => {
  const [environment, setEnvironment] =
    useState<RentabloEnvironment>(initialEnvironment);
  const [email, setEmail] = useState<string>("");
  const [password, setPassword] = useState<string>("");
  const [error, setError] = useState<string>("");
  const [isSigningIn, setIsSigningIn] = useState<boolean>(false);

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setError("");
    setIsSigningIn(true);
    try {
      await invoke("sign_in_to_rentablo", { environment, email, password });
      onSignedIn();
    } catch (reason) {
      setError(String(reason));
    } finally {
      setPassword("");
      setIsSigningIn(false);
    }
  };

  return (
    <form className="space-y-4" onSubmit={handleSubmit}>
      <div className="space-y-2">
        <Label htmlFor="rentablo-environment">System</Label>
        <Select
          onValueChange={(value) =>
            setEnvironment(value as RentabloEnvironment)
          }
          value={environment}
        >
          <SelectTrigger id="rentablo-environment">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={RentabloEnvironment.Sandbox}>
              Test system (sandbox.rentablo.de)
            </SelectItem>
            <SelectItem value={RentabloEnvironment.Production}>
              Rentablo (rentablo.de)
            </SelectItem>
          </SelectContent>
        </Select>
      </div>
      <div className="space-y-2">
        <Label htmlFor="rentablo-email">E-mail</Label>
        <Input
          autoComplete="username"
          id="rentablo-email"
          onChange={(e) => setEmail(e.target.value)}
          value={email}
        />
      </div>
      <div className="space-y-2">
        <Label htmlFor="rentablo-password">Password</Label>
        <Input
          autoComplete="current-password"
          id="rentablo-password"
          onChange={(e) => setPassword(e.target.value)}
          type="password"
          value={password}
        />
        <p className="text-slate-500 text-xs">
          Used once to sign in and not stored. YouFinance keeps only a token for
          later syncs.
        </p>
      </div>
      {error && (
        <div
          className="rounded border border-red-200 bg-red-50 p-3 text-red-700 text-sm"
          role="alert"
        >
          {error}
        </div>
      )}
      <Button
        className="w-full"
        disabled={!(email && password) || isSigningIn}
        type="submit"
      >
        {isSigningIn ? "Signing in..." : "Sign in to Rentablo"}
      </Button>
    </form>
  );
};

export default RentabloLoginForm;

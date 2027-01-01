"use client";

import { useState } from "react";
import BankAccountDataProviderAddModal from "@/components/BankAccountDataProvider/add-modal";
import BankAccountDataProviderList from "@/components/BankAccountDataProvider/list";
import { Button } from "@/components/ui/button";

export default function BankAccountDataProviderPage() {
  const [isModalOpen, setModalOpen] = useState(false);
  const [providersVersion, setProvidersVersion] = useState<number>(0);

  const openModal = () => setModalOpen(true);
  const closeModal = () => setModalOpen(false);

  return (
    <div className="space-y-4">
      <BankAccountDataProviderList key={providersVersion} />
      <Button onClick={openModal}>Add New Provider</Button>
      <BankAccountDataProviderAddModal
        closeModal={closeModal}
        isOpen={isModalOpen}
        onAdded={() => setProvidersVersion((prev) => prev + 1)}
      />
    </div>
  );
}

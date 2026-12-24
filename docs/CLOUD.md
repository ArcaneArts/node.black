# node.black cloud

Status: parked. The owner has not decided what they want from cloud, so nothing here is planned or scheduled. It is kept because the research was done. If it happens, it arrives as a [driver](DESIGN.md#drivers).

## What we rent and what we build

From a provider we take CPU, memory, disk and network. We do not use their managed databases, functions, queues or dashboards. Any company that rents a Linux machine will do, and so will a server we own in a rack.

| Rented | Ours |
| --- | --- |
| Machines | Deciding what runs where |
| Disks | Replicated storage, databases, backups |
| Public IP addresses | Private network, routing, domains, certificates |
| Power and bandwidth | Isolation, deploys, logs, metrics, cost tracking |

Moving providers then means renting a machine somewhere else and draining the old one.

## Machines

A machine is a node. Each runs `nbk` in [edge mode](LATER.md#the-edge) and dials out to the server, the same as a box at home.

A provider driver is small on purpose:

```rust
trait MachineDriver {
    async fn offers(&self) -> Result<Vec<Offer>>;      // size, region, price, abilities
    async fn create(&self, offer: OfferId, join: JoinToken) -> Result<MachineId>;
    async fn destroy(&self, id: MachineId) -> Result<()>;
    async fn list(&self) -> Result<Vec<RentedMachine>>; // finds machines we pay for and forgot
}
```

Hardware we own needs no driver. Run `nbk join <token>` on it.

Each machine reports what it can do: CPU type, memory, disks, region, GPU, and whether it can run virtual machines. A **pool** is a named group of machines, and a folder can say which pools its workloads may use.

## Workloads

| Node type | What it is |
| --- | --- |
| Service | Runs all the time, from a repo or an image. Has addresses, logs, metrics and versions. |
| Job | Runs once or on a schedule. CI is a job. |
| Virtual machine | A full machine with its own disk and a login |
| Database | Postgres run by us, with backups. Draws like any other database node. |
| Domain | A name pointing at a service, with its certificate |

Anything that listens can use HTTP, plain TCP or UDP, so game servers are ordinary services.

### Isolation

A container shares the host's kernel, so one kernel bug lets it out. That is fine for code its owner trusts, and not fine for a friend's code or something an AI wrote a minute ago.

| Level | Used for |
| --- | --- |
| Container | The operator's own services |
| Small virtual machine | Invited people's code, agent sandboxes, CI for pull requests from outside |

Small virtual machines need hardware support that not every rented machine exposes:

| Provider | Can it run them? |
| --- | --- |
| AWS | Yes, on [listed Intel types since 2026](https://aws.amazon.com/about-aws/whats-new/2026/06/nested-virtualization-intel-us-gov-cloud/). Off until enabled. |
| Google Cloud | Yes, on supported types, when enabled |
| DigitalOcean | [Reported to work](https://plori.ai/blog/firecracker-host-cost-comparison), with no official promise |
| Hetzner | Dedicated servers yes, Cloud plans no, per the same report |
| Our own hardware | Yes |

Placement treats this as a requirement. If no machine qualifies, the workload fails to start and says why. It never drops to a weaker level.

[Cloud Hypervisor](https://github.com/cloud-hypervisor/cloud-hypervisor) and [Firecracker](https://github.com/firecracker-microvm/firecracker) are both written in Rust. We lean toward Cloud Hypervisor because it handles small sandboxes and full virtual machines, so we would run one of them and not two.

### Why not Kubernetes

It would bring a second API, a second permission system and a second database for the desired state, all of which node.black already has. The part we need is small: each service has a wanted state in the database, and each machine works to match it. We can also run standard images, so nothing is locked in.

## Network

- Machines find each other by key and connect directly when they can, even across providers. [iroh](https://github.com/n0-computer/iroh) is the candidate for `nbk` traffic.
- Workloads get a private network that spans machines. WireGuard is the default choice.
- Our proxy accepts public traffic, handles certificates and routes by domain. Services have no public address unless given one.
- Providers charge for traffic leaving their network. Copies placed across providers cost money on every write, so the storage screen shows that before you choose it.

## Storage from rented disks

A pool volume keeps each block on more than one machine, in different places where possible.

[Garage](https://github.com/deuxfleurs-org/garage) comes first. It is an S3-compatible store in Rust built for a few machines in different locations, under AGPL-3.0. It sits behind the same volume interface as any bucket, so we can replace it. It ignores "only if absent" writes, which is why [file ownership](LATER.md#more-than-one-server) does not depend on the bucket. MinIO is not a candidate, since its repository [was archived in 2026](https://wz-it.com/en/blog/minio-successor-s3-storage-comparison/).

### Disks for running workloads

A running database needs a fast disk, and a pool volume is not one. Workloads use the local disk of their machine, and we ship snapshots and database logs to a volume continuously. If the machine dies, the workload starts elsewhere from the last shipped state and loses the last few seconds. Real-time replicated disks would remove that loss. They are slow across regions and hard to build, so we wait until someone needs them.

## Money

- Every folder shows what it costs now and this month.
- A budget is a hard limit on starting new things. It never kills something that is running.
- A machine that nothing uses is listed with its price. So is a machine the provider bills us for that has no node.
- Each invited person has a quota for CPU, memory and disk. Renting capacity to strangers is a different business with fraud and abuse to handle, and it is not planned.

## Build in steps

1. **You choose the machine.** Join machines, run a container on the one you pick, logs, metrics, shell, domains and certificates.
2. **It chooses the machine.** Placement by ability and free capacity, small virtual machines, quotas, deploy on push. If a machine dies, its workloads restart elsewhere.
3. **It rents the machine.** Add capacity when full and drain it when idle, inside a budget.
4. **It has its own storage.** Pool volumes and managed Postgres.

Steps 1 and 2 are enough to stop renting managed services for small projects.

## What could go wrong

- A stale server and a new one both think they own a workload. This uses the same ownership rule as node files, with the same tests.
- The control server dies. Running services must keep running and serving traffic without it. Only changes wait.
- A provider suspends the account. Nothing important may exist at only one provider, and the restore test has to run on a different one.

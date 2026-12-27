<?php
namespace App\Mail;

use App\Models\User;
require_once __DIR__ . '/helpers.php';

const VERSION = '1';

/**
 * Sends mail.
 */
#[Service]
final class Mailer implements Sender
{
    public const LIMIT = 5;
    private const SALT = 'x';

    public function __construct(private Transport $transport) {}

    /** Sends one. */
    public function send(
        User $to,
        string $body = '',
    ): bool {
        return true;
    }

    private function log(): void {}
}

interface Sender { public function send(User $to): bool; }
trait Queues { function later() {} }
enum Status: string { case Sent = 'sent'; }
function helper(int $n): int { return $n; }

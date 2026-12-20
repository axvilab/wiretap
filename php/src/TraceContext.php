<?php

namespace Axvi\Wiretap;

/**
 * W3C trace ids: a trace id of 32 hex digits and a span id of 16.
 */
final class TraceContext
{
    public function __construct(
        public readonly string $traceId,
        public readonly string $spanId,
    ) {}

    public static function fresh(): self
    {
        return new self(static::newTraceId(), static::newSpanId());
    }

    public static function newTraceId(): string
    {
        return bin2hex(random_bytes(16));
    }

    public static function newSpanId(): string
    {
        return bin2hex(random_bytes(8));
    }
}

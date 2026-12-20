<?php

namespace Axvi\Wiretap\Tests\Feature;

use Axvi\Wiretap\Tests\FeatureTestCase;
use Illuminate\Support\Facades\Mail;
use Illuminate\Support\Facades\Route;

class MailTest extends FeatureTestCase
{
    protected function defineEnvironment($app): void
    {
        parent::defineEnvironment($app);
        $app['config']->set('mail.default', 'array');
    }

    public function test_a_mail_carries_the_trace_and_reports_its_message_id(): void
    {
        Route::get('/welcome', function () {
            Mail::raw('Welcome!', fn ($message) => $message->to('ann@example.com')->cc('bob@example.com')->subject('Hi'));

            return 'sent';
        });

        $this->get('/welcome')->assertOk();

        $sent = Mail::mailer('array')->getSymfonyTransport()->messages()->first();
        $traceId = $this->traces('request')[0]['trace_id'];
        $this->assertSame($traceId, $sent->getOriginalMessage()->getHeaders()->get('X-Wiretap-Trace')->getBodyAsString());

        $mail = $this->driver->payloads[0]['mails'][0];
        $this->assertSame($traceId, $mail['trace_id']);
        $this->assertSame(['bob@example.com'], $mail['cc']);
        $this->assertSame($sent->getMessageId(), $mail['message_id']);
    }
}

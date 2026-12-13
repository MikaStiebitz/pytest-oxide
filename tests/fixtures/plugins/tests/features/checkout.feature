Feature: Checkout
    Scenario: Paying for two items
        Given a cart with an apple and a pear
        When I check out
        Then I pay 7

    Scenario: Paying for nothing
        Given an empty cart
        When I check out
        Then I pay 0

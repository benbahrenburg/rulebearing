package com.shop.injection;

class Injected {
    @org.springframework.beans.factory.annotation.Autowired Runnable autowired;

    @org.springframework.beans.factory.annotation.Value("${name}") String value;

    @com.google.inject.Inject Runnable guice;

    @javax.inject.Inject Runnable javax;

    @javax.annotation.Resource Runnable javaxResource;

    @jakarta.inject.Inject Runnable jakarta;

    @jakarta.annotation.Resource Runnable jakartaResource;
}
